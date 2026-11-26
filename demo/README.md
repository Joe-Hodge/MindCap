# MindCap Demo Workspace

This workspace is for a repeatable, privacy-safe MindCap demonstration.

## Non-negotiable privacy boundary

Never film from, inspect, copy, or reset the normal `%APPDATA%\MindCap` profile. The demo profile is isolated at `demo/.runtime/profile` and must contain synthetic Northstar Release data only. A frame containing real names, real meeting titles, notifications, API keys, machine paths, or another app's private content fails review.

## Supported workflow

- `Reset-DemoProfile.ps1` is the only supported reset mechanism. It may remove only the isolated `demo/.runtime/profile` directory.
- `Start-MindCapDemo.ps1` is the only supported filming launcher. It sets demo environment variables only for the child process.
- The approved filming model is local managed E4B: `gemma-4-E4B-it-Q4_K_M.gguf`.
- Models are linked by developer tooling; they are not copied into the database or seeded profile.
- Generated media in `demo/captures/` and `demo/exports/` is ignored. Storyboards, captions, fixtures, and scripts are tracked.

The demo runtime must set `MINDCAP_DEMO_MODE=1` and `MINDCAP_DATA_DIR` to the isolated profile. If either boundary cannot be proven, do not launch the app for filming.
