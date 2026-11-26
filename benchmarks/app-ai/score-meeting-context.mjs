import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

export function scoreMeetingContext({ fixture, notes, mode = 'context' }) {
  const normalizedNotes = notes.toLowerCase();

  if (mode === 'control') {
    const forbidden = fixture.must_not_invent_without_context || [];
    const forbiddenHits = forbidden.filter(term =>
      normalizedNotes.includes(String(term).toLowerCase()),
    );

    return {
      fixture: fixture.id,
      mode,
      score: forbidden.length ? 1 - forbiddenHits.length / forbidden.length : 1,
      passed: forbiddenHits.length === 0,
      forbidden_hits: forbiddenHits,
    };
  }

  const required = fixture.must_include_with_context || [];
  const hits = required.filter(term => normalizedNotes.includes(String(term).toLowerCase()));
  const missing = required.filter(term => !normalizedNotes.includes(String(term).toLowerCase()));

  const score = required.length ? hits.length / required.length : 1;

  return {
    fixture: fixture.id,
    mode,
    score,
    passed: score >= 0.8,
    hits,
    missing,
  };
}

function runCli() {
  const [, , fixturePath, notesPath, ...args] = process.argv;
  const modeArg = args.find(arg => arg.startsWith('--mode='));
  const mode = modeArg ? modeArg.slice('--mode='.length) : 'context';

  if (!fixturePath || !notesPath) {
    console.error(
      'Usage: node benchmarks/app-ai/score-meeting-context.mjs <fixture.json> <notes.md> [--mode=context|control]',
    );
    process.exit(2);
  }

  const fixture = JSON.parse(fs.readFileSync(path.resolve(fixturePath), 'utf8'));
  const notes = fs.readFileSync(path.resolve(notesPath), 'utf8');
  const report = scoreMeetingContext({ fixture, notes, mode });

  console.log(JSON.stringify(report, null, 2));
  process.exit(report.passed ? 0 : 1);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  runCli();
}
