const IDLE_FLOOR = 0.005;
const RAW_RMS_SPEECH_CEILING = 0.018;
const QUIET_PERCENT_VOLUME_CEILING = 6;
const LOUD_PERCENT_VOLUME_CEILING = 42;

export function normalizeQuickRecordVolume(value) {
  const volume = Math.max(0, Number(value) || 0);
  let ceiling = RAW_RMS_SPEECH_CEILING;
  if (volume > 8) {
    ceiling = LOUD_PERCENT_VOLUME_CEILING;
  } else if (volume > 1) {
    ceiling = QUIET_PERCENT_VOLUME_CEILING;
  }

  return Math.min(1, volume / ceiling);
}

export function shapeQuickRecordVolume(value) {
  const normalized = normalizeQuickRecordVolume(value);
  return Math.max(IDLE_FLOOR, Math.pow(normalized, 0.72));
}

export function quickRecordAnimationEnergy(value, { isRecording = false } = {}) {
  void isRecording;
  const shaped = shapeQuickRecordVolume(value);
  return shaped;
}

export function smoothQuickRecordEnergy(current, target, attack = 0.34, release = 0.12) {
  const from = Math.max(0, Number(current) || 0);
  const to = Math.max(0, Number(target) || 0);
  const rate = to > from ? attack : release;
  return from + (to - from) * rate;
}

export function buildQuickRecordWavePath(
  samples,
  {
    scale = 1,
    phase = 0,
    width = 240,
    centerY = 17,
    amplitude = 10,
  } = {},
) {
  if (!Array.isArray(samples) || samples.length === 0) {
    return `M0 ${centerY}`;
  }

  const step = width / Math.max(1, samples.length - 1);
  const points = samples.map((sample, index) => {
    const x = index * step;
    const envelope = 0.48 + 0.52 * Math.sin((index / Math.max(1, samples.length - 1)) * Math.PI);
    const carrier = Math.sin(index * 1.18 + phase);
    const y = centerY + carrier * sample * amplitude * envelope * scale;
    return { x, y };
  });

  let path = `M${points[0].x.toFixed(1)} ${points[0].y.toFixed(1)}`;
  for (let index = 1; index < points.length; index++) {
    const prev = points[index - 1];
    const point = points[index];
    const midX = (prev.x + point.x) / 2;
    path += ` C${midX.toFixed(1)} ${prev.y.toFixed(1)}, ${midX.toFixed(1)} ${point.y.toFixed(1)}, ${point.x.toFixed(1)} ${point.y.toFixed(1)}`;
  }
  return path;
}
