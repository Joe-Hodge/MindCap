import argparse
import json
import math
import time
from pathlib import Path

import soundfile as sf
import torch
from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor


def parse_args():
    parser = argparse.ArgumentParser(description="Benchmark-only Granite Speech transcriber.")
    parser.add_argument("--input", required=True, help="16 kHz mono WAV input.")
    parser.add_argument("--out", required=True, help="Output Markdown path. JSON artifact is written beside it.")
    parser.add_argument("--model", default="ibm-granite/granite-speech-4.1-2b")
    parser.add_argument("--device", default="cuda" if torch.cuda.is_available() else "cpu")
    parser.add_argument("--chunk-seconds", type=float, default=40.0)
    parser.add_argument("--prompt", default="<|audio|>transcribe the speech with proper punctuation and capitalization.")
    parser.add_argument("--candidate-model", default=None)
    return parser.parse_args()


def load_audio(path: Path):
    wav, sample_rate = sf.read(str(path), dtype="float32", always_2d=False)
    if sample_rate != 16000:
        raise ValueError(f"Expected 16 kHz audio, got {sample_rate} Hz")
    if getattr(wav, "ndim", 1) != 1:
        wav = wav.mean(axis=1)
    return wav, sample_rate


def decode_chunk(model, processor, tokenizer, prompt, wav, device):
    chat = [{"role": "user", "content": prompt}]
    rendered_prompt = tokenizer.apply_chat_template(chat, tokenize=False, add_generation_prompt=True)
    model_inputs = processor(rendered_prompt, wav, device=device, return_tensors="pt").to(device)
    model_outputs = model.generate(**model_inputs, max_new_tokens=512, do_sample=False, num_beams=1)
    num_input_tokens = model_inputs["input_ids"].shape[-1]
    new_tokens = model_outputs[0, num_input_tokens:].unsqueeze(0)
    return tokenizer.batch_decode(new_tokens, add_special_tokens=False, skip_special_tokens=True)[0].strip()


def main():
    args = parse_args()
    input_path = Path(args.input)
    out_md = Path(args.out)
    out_json = out_md.with_suffix(".json")
    out_md.parent.mkdir(parents=True, exist_ok=True)

    wav, sample_rate = load_audio(input_path)
    duration_seconds = len(wav) / sample_rate
    chunk_samples = int(args.chunk_seconds * sample_rate)
    total_chunks = math.ceil(len(wav) / chunk_samples)

    dtype = torch.bfloat16 if args.device.startswith("cuda") else torch.float32
    processor = AutoProcessor.from_pretrained(args.model)
    tokenizer = processor.tokenizer
    model = AutoModelForSpeechSeq2Seq.from_pretrained(
        args.model,
        device_map=args.device,
        torch_dtype=dtype,
    )
    model.eval()

    segments = []
    start_time = time.perf_counter()
    for index, start_sample in enumerate(range(0, len(wav), chunk_samples), start=1):
        end_sample = min(start_sample + chunk_samples, len(wav))
        start_sec = start_sample / sample_rate
        end_sec = end_sample / sample_rate
        text = decode_chunk(model, processor, tokenizer, args.prompt, wav[start_sample:end_sample], args.device)
        segments.append({"start": start_sec, "end": end_sec, "text": text})
        print(f"[{index}/{total_chunks}] {start_sec:.1f}-{end_sec:.1f}s {text[:100]}", flush=True)

    elapsed_ms = int((time.perf_counter() - start_time) * 1000)
    artifact = {
        "source_audio": str(input_path),
        "reference": None,
        "model": args.candidate_model or f"transformers/{args.model}/{args.chunk_seconds:g}s-chunks",
        "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "duration_seconds": duration_seconds,
        "elapsed_ms": elapsed_ms,
        "real_time_factor": elapsed_ms / 1000.0 / duration_seconds if duration_seconds else 0.0,
        "segments": segments,
    }
    out_json.write_text(json.dumps(artifact, indent=2), encoding="utf-8")
    out_md.write_text("\n\n".join(segment["text"] for segment in segments), encoding="utf-8")
    print(f"Wrote {out_json} and {out_md}; RTF {artifact['real_time_factor']:.3f}")


if __name__ == "__main__":
    main()
