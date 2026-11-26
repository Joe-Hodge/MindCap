import argparse
import inspect
import json
import tempfile
import time
import wave
from pathlib import Path


def parse_args(argv=None):
    parser = argparse.ArgumentParser(
        description="Research-only NeMo ASR transcriber that writes MindCap ASR benchmark artifacts."
    )
    parser.add_argument("--input", required=True, help="16 kHz mono WAV input path")
    parser.add_argument("--out", required=True, help="Markdown output path; JSON is written beside it")
    parser.add_argument("--model", required=True, help="NeMo or Hugging Face model id")
    parser.add_argument("--device", default="cuda", choices=["cuda", "cpu"])
    parser.add_argument(
        "--chunk-seconds",
        type=float,
        default=0.0,
        help="Split long audio into fixed chunks before transcribing. 0 means whole file.",
    )
    parser.add_argument(
        "--segments-from",
        default="",
        help="Use segment start/end boundaries from an existing MindCap transcript artifact JSON.",
    )
    return parser.parse_args(argv)


def coerce_transcript_text(result):
    if isinstance(result, str):
        return result
    if isinstance(result, dict):
        return result.get("text", "")
    text = getattr(result, "text", None)
    if text is not None:
        return text
    if isinstance(result, (list, tuple)) and result:
        return coerce_transcript_text(result[0])
    return str(result)


def wav_duration_seconds(path):
    with wave.open(str(path), "rb") as wav:
        return wav.getnframes() / float(wav.getframerate())


def patch_nemo_unified_config_compat():
    """Allow newer unified Parakeet configs to load in the pinned research NeMo venv."""
    from nemo.collections.asr.modules import ConformerEncoder

    if getattr(ConformerEncoder.__init__, "_mindcap_unified_compat", False):
        return

    original_init = ConformerEncoder.__init__
    accepted_kwargs = set(inspect.signature(original_init).parameters)

    def compat_init(self, *args, **kwargs):
        att_chunk_context_size = kwargs.pop("att_chunk_context_size", None)
        if att_chunk_context_size is not None and "att_context_size" not in kwargs:
            kwargs["att_context_size"] = att_chunk_context_size
        kwargs = {key: value for key, value in kwargs.items() if key in accepted_kwargs}
        return original_init(self, *args, **kwargs)

    compat_init._mindcap_unified_compat = True
    ConformerEncoder.__init__ = compat_init


def split_wav(input_path, chunk_seconds, tmpdir, segments_from=""):
    if segments_from:
        artifact = json.loads(Path(segments_from).read_text(encoding="utf-8"))
        return split_wav_by_segments(input_path, artifact.get("segments", []), tmpdir)

    if chunk_seconds <= 0:
        duration = wav_duration_seconds(input_path)
        return [{"path": input_path, "start": 0.0, "end": duration}]

    chunks = []
    with wave.open(str(input_path), "rb") as src:
        channels = src.getnchannels()
        sample_width = src.getsampwidth()
        sample_rate = src.getframerate()
        if channels != 1 or sample_rate != 16000:
            raise ValueError(f"expected 16 kHz mono WAV, got {sample_rate} Hz / {channels} channel(s)")
        chunk_frames = max(1, int(chunk_seconds * sample_rate))
        index = 0
        start_frame = 0
        while True:
            frames = src.readframes(chunk_frames)
            if not frames:
                break
            frame_count = len(frames) // sample_width // channels
            chunk_path = Path(tmpdir) / f"chunk_{index:04d}.wav"
            with wave.open(str(chunk_path), "wb") as dst:
                dst.setnchannels(channels)
                dst.setsampwidth(sample_width)
                dst.setframerate(sample_rate)
                dst.writeframes(frames)
            chunks.append(
                {
                    "path": chunk_path,
                    "start": start_frame / sample_rate,
                    "end": (start_frame + frame_count) / sample_rate,
                }
            )
            start_frame += frame_count
            index += 1
    return chunks


def split_wav_by_segments(input_path, segments, tmpdir):
    chunks = []
    with wave.open(str(input_path), "rb") as src:
        channels = src.getnchannels()
        sample_width = src.getsampwidth()
        sample_rate = src.getframerate()
        if channels != 1 or sample_rate != 16000:
            raise ValueError(f"expected 16 kHz mono WAV, got {sample_rate} Hz / {channels} channel(s)")

        for index, segment in enumerate(segments):
            start = max(0.0, float(segment.get("start", 0.0)))
            end = max(start, float(segment.get("end", start)))
            start_frame = int(start * sample_rate)
            end_frame = int(end * sample_rate)
            if end_frame <= start_frame:
                continue
            src.setpos(start_frame)
            frames = src.readframes(end_frame - start_frame)
            if not frames:
                continue
            chunk_path = Path(tmpdir) / f"segment_{index:04d}.wav"
            with wave.open(str(chunk_path), "wb") as dst:
                dst.setnchannels(channels)
                dst.setsampwidth(sample_width)
                dst.setframerate(sample_rate)
                dst.writeframes(frames)
            chunks.append({"path": chunk_path, "start": start, "end": end})
    return chunks


def main(argv=None):
    args = parse_args(argv)
    input_path = Path(args.input)
    out_path = Path(args.out)
    started = time.perf_counter()

    import torch
    import nemo.collections.asr as nemo_asr
    from omegaconf import open_dict

    patch_nemo_unified_config_compat()

    device = args.device
    if device == "cuda" and not torch.cuda.is_available():
        device = "cpu"

    model = nemo_asr.models.ASRModel.from_pretrained(model_name=args.model)
    with open_dict(model.cfg):
        if model.cfg.get("validation_ds") is None:
            model.cfg.validation_ds = {}
        if model.cfg.get("test_ds") is None:
            model.cfg.test_ds = {}
    model = model.to(device)
    model.eval()

    transcribe_started = time.perf_counter()
    segments = []
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmpdir:
        chunks = split_wav(input_path, args.chunk_seconds, tmpdir, args.segments_from)
        with torch.inference_mode():
            result = model.transcribe([str(chunk["path"]) for chunk in chunks], batch_size=1)
        results = result if isinstance(result, list) else [result]
        for chunk, chunk_result in zip(chunks, results):
            text = coerce_transcript_text(chunk_result).strip()
            if text:
                segments.append(
                    {
                        "start": chunk["start"],
                        "end": chunk["end"],
                        "text": text,
                    }
                )
    elapsed_ms = int((time.perf_counter() - started) * 1000)
    transcribe_ms = int((time.perf_counter() - transcribe_started) * 1000)

    duration_seconds = wav_duration_seconds(input_path)
    artifact = {
        "input_path": str(input_path.resolve()),
        "model": f"nemo/{args.model}",
        "duration_seconds": duration_seconds,
        "elapsed_ms": elapsed_ms,
        "real_time_factor": elapsed_ms / 1000.0 / duration_seconds if duration_seconds else 0.0,
        "segment_count": len(segments),
        "segments": segments,
        "runtime_metadata": {
            "device": device,
            "transcribe_ms": transcribe_ms,
            "chunk_seconds": args.chunk_seconds,
            "segments_from": args.segments_from,
        },
    }

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.with_suffix(".json").write_text(json.dumps(artifact, indent=2), encoding="utf-8")

    md = [
        "# NeMo ASR Transcript",
        "",
        f"- Model: nemo/{args.model}",
        f"- Device: {device}",
        f"- Duration: {duration_seconds:.1f}s",
        f"- Elapsed: {elapsed_ms / 1000.0:.1f}s",
        f"- RTF: {artifact['real_time_factor']:.3f}",
        "",
    ]
    for segment in segments:
        md.extend(
            [
                f"**NeMo** ({segment['start']:.2f}-{segment['end']:.2f})",
                segment["text"],
                "",
            ]
        )
    out_path.write_text("\n".join(md), encoding="utf-8")

    print(
        f"wrote {artifact['segment_count']} segment(s) to {out_path} in {elapsed_ms / 1000.0:.1f}s "
        f"(RTF {artifact['real_time_factor']:.3f})"
    )


if __name__ == "__main__":
    main()
