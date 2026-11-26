export function shouldResetLiveTranscriptSurface({
  previousSessionId,
  nextSessionId,
  hasLiveSurface,
}) {
  return Boolean(hasLiveSurface && previousSessionId && previousSessionId !== nextSessionId);
}
