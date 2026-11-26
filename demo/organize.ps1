$src = Join-Path $PSScriptRoot "captures"
$dst = Join-Path $PSScriptRoot "portfolio"
New-Item -ItemType Directory -Force -Path $dst | Out-Null

Copy-Item -Path "$src\01_home_dashboard.png" -Destination "$dst\01_home_dashboard.png" -Force
Copy-Item -Path "$src\02_notes_library.png" -Destination "$dst\02_notes_library.png" -Force
Copy-Item -Path "$src\03_session_detail_notes.png" -Destination "$dst\03_session_notes_header.png" -Force
Copy-Item -Path "$src\03b_session_notes_scrolled.png" -Destination "$dst\04_session_ai_synthesis.png" -Force
Copy-Item -Path "$src\03c_session_transcript.png" -Destination "$dst\05_session_verbatim_transcript.png" -Force
Copy-Item -Path "$src\04_people_directory.png" -Destination "$dst\06_people_directory.png" -Force
Copy-Item -Path "$src\05_person_detail.png" -Destination "$dst\07_person_detail_dossier.png" -Force
Copy-Item -Path "$src\06_ask_chat_local_memory.png" -Destination "$dst\08_chat_local_memory.png" -Force
Copy-Item -Path "$src\07_activity_ledger_timeline.png" -Destination "$dst\09_activity_screen_ledger.png" -Force
Copy-Item -Path "$src\08_settings_view.png" -Destination "$dst\10_settings_ai_models.png" -Force

Get-ChildItem -Path $dst | Select-Object Name, Length | Format-Table -AutoSize
