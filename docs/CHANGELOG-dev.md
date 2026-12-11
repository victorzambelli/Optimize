# Optimize 2.0 — By King

Abra `App\Optimize.exe`. Requer .NET 10 Desktop Runtime, necessário na versão framework-dependent. Não mova o executável sem os arquivos que o acompanham.

- Analisar armazenamento é somente leitura e identifica exclusivamente regras de cache conhecidas, não toda a unidade.
- Limpar itens selecionados exige confirmação. Arquivos em uso, modificados, recentes, protegidos, desconhecidos e caminhos com reparse points são ignorados. Não encerra aplicativos por padrão. Apps compatíveis abertos ficam desmarcados; a seleção explícita e confirmação permitem fechamento normal e tentativa de reabertura, sem forçar. Salve seu trabalho antes; abas, janelas e chamadas não têm restauração garantida.
- Shaders e logs antigos são opcionais, desmarcados por padrão. A recompilação de shaders pode causar lentidão temporária.
- Dados pessoais, perfis, credenciais, sessões, bancos, dependências, instaladores e lixeira ficam fora da limpeza automática.
- Manutenção do Windows é separada; comandos DISM/SFC e DNS exigem confirmação e elevação. Armazenamento e TRIM abrem interfaces oficiais.
- Não existe garantia absoluta de risco zero. Esta versão não inclui a limpeza de atualizações NVIDIA, LocalCache do Claude, atualizadores, caches de desenvolvimento ou temporários genéricos.
- O optimize.bat original não foi alterado.

## Testes
`self-test.txt` registra a exclusão de arquivos de teste sintéticos, nunca de dados reais. `audit-readonly.txt` registra análise sem exclusão.
Para compilar: `dotnet publish -c Release -o App`.

## Ampliação da limpeza
- Steam (cache HTML), Epic Games (webcache conhecido e logs antigos) e Streamlabs (Code Cache).
- Temporários: %TEMP% e %TMP% quando apontam para AppData\Local\Temp e Windows\Temp, respectivamente; somente arquivos de padrão conhecido, na raiz, com 30+ dias sem uso e confirmação. Não remove subpastas, autosaves ou temporários de caminhos customizados.
- Manutenção: cleanmgr interativo, armazenamento/Windows Update pelo Windows, revisão da Lixeira, DISM AnalyzeComponentStore / StartComponentCleanup, defrag /O e Flush DNS. O fluxo guiado requer confirmação e não usa presets silenciosos.
- Pip e NuGet HTTP via comandos oficiais opcionais, com verificação de processos de desenvolvimento. Não remove global-packages.
- NVIDIA UpdateFramework e Claude LocalCache: acesso de revisão, sem exclusão automática.
- Testes: self-test-completion.txt, temp-test-completion.txt e audit-completion.txt. Nenhuma limpeza real foi executada.
## Storage Explorer (2.2)
- Independent read-only local-drive/folder scanner with cancellation and partial-result reporting; logical byte sizes, no reparse traversal, no elevation or deletion.
- Folder drill-down and proportional folder treemap; direct files aggregated; largest 1000 files, extension statistics, filtered lists.
- Optional known-cache report using the existing Cleaner rules; separate Cleaner scan/confirmation required.
- Optional duplicate hash verification (SHA-256, up to 200 candidates from the largest 1000, 2 GiB read budget; no deletion or claim of reclaimable physical space).
- Research/windirstat-pe-imports.json: REA 6.8.0 static import evidence for local WinDirStat 1.1.2.80 x86; FindFirstFileW, FindNextFileW and GetDiskFreeSpaceW imports are observed, not proven runtime call paths. No source copied from the GPL-3.0 WinDirStat repository.
- Validation: storage-test-storage-release.txt, duplicate-test-storage-release.txt, self-test-storage-release.txt, temp-test-storage-release.txt, cancel-test-storage-release.txt, storage-audit-windirstat.txt, storage-audit-c.txt.
- Full C: test was deliberately cancelled after 25 seconds: partial result only. No MFT accelerator, exact physical allocation/hardlink accounting, exhaustive search, full-file treemap or unrestricted duplicate scan yet.
## Storage Explorer 2.3 — parallel metadata scan
- Default bounded parallel scanner using FileSystemEnumerable, 2–4 workers, original sequential fallback. Existing full ancestor/reparse checks remain. No MFT/raw-volume reader shipped.
- LocalAppData benchmark: sequential 3.63 / 3.62 s; parallel 1.78 / 1.80 s; both 23,154,610,924 logical bytes, 146,504 files, 16,346 directories, 78 skipped.
- C: parallel traversal 15.67 s, 95,292,048,343 logical bytes, 516,228 files, 151,155 directories, 289 skipped; completed traversal with partial coverage. No cleanup.
- Fixture parity and junction exclusion verified; six regression tests passed. USN journal queried read-only; direct MFT sizing and hardlink accounting still pending.
- Drive selector follows a typed folder's drive without replacing the folder path.
## Storage Explorer 2.5
- Optional metadata-only allocated-size measurement with FILE_STANDARD_INFO and FILE_ID_INFO, counts file identity once per selected subtree. Skips changed, inaccessible, offline and reparse entries; supports cancellation. Does not measure volume metadata or all alternate data streams.
- Volume occupancy displayed independently of logical scan totals.
- Hardlink fixture: 16386 logical bytes, 12288 allocated bytes, one repeated identity excluded. Eight regression tests passed.
- WinDirStat installation directory: 750624 logical bytes (matches independent Windows enumeration), 753664 allocated bytes; three verified entries, zero skipped.
- Direct MFT reader and full WinDirStat performance comparison still pending. This is not the 3.0 release.
## Storage Explorer 2.7
- Duplicate verification now considers equal-size candidates throughout the retained file index, not just the top 1000. Reads at most 2000 candidates and 2 GiB; prioritizes larger size groups and reports limited coverage. No deletion.
- Regression fixture: 1001 larger files exclude both true duplicate files from the top 1000; SHA-256 still identifies the correct pair and rejects a same-size different file.
- Optimize 2.6 UI benchmark: 2.63 s after Analyze click; WinDirStat 1.1.2.80: 10.97 s including launch, verified transition from Scanning to normal title. Timings are preliminary and not strictly comparable.
- NTFS/MFT capability probe exists; actual raw MFT reader is not implemented or validated. Standard user session denies direct access. No elevation attempted.
## 2.8
Cleaner uses exclusive metadata/delete handle, validates resolved path and handle metadata, rejects multi-link and encrypted entries, and only then marks the handle for deletion. Nine synthetic tests pass. Read-only audit: 3853 candidates, 636633901 bytes; no real cleanup. Storage Explorer opens Cleaner for a new analysis, never automatic deletion. Direct MFT engine remains unimplemented; validation requires an authorized administrative session. No claims of zero risk.

## 3.0 RC1
Release candidate: file identity (volume, file ID, creation and change time) captured during preview and rechecked on the exclusive handle before deletion. Synthetic replacement with identical name/size/write timestamp preserved. Nine automated regression tests passed; real audit 3853 candidates / 636633901 bytes, no deletion. Restart audit read-only; real applications were not closed. MFT remains experimental diagnostic only; complete MFT engine and real cleanup/relaunch validation remain pending. Published product version 3.0.0-rc.1.

## Optimize 3.0.0 — Storage & Optimization Suite (2026-12-09)
Launch from App\Optimize.exe. Source is in Source\; Optimize.csproj and Optimize.ico stay at repository root. Reports\ contains previous reports and a relocation manifest; Reports\3.0\ contains the final nine passing tests, read-only cleaner audit and restart audit. Tests\ retains synthetic fixtures and isolated test runtime. Old report fixture paths refer to pre-relocation locations; consult the manifest. Backups and Research preserved; App\Config and App\Logs preserved. No user files or reports deleted during organization.
Supported scope: conservative Cleaner, manual Windows maintenance, parallel/sequential storage scans, bounded file index and duplicate verification, logical size and optional handle-based allocated-size/identity accounting. Full direct MFT scan is not implemented; the explicitly labeled experimental diagnostic has not been validated in an elevated session. Real third-party application close/relaunch remains unverified; no claim of guaranteed browser session restoration or zero risk. No actual user cache deletion was performed by final validation. Final audit: 3720 candidates / 579753343 bytes, not guaranteed reclaimable. Build zero warnings/errors; nine synthetic tests passed. User reported ordinary cleaning appeared normal. Release 3.0 ships the validated conventional scanning scope, not a full MFT engine.
## 3.1 — Limpeza Completa (2026-12-11)
Novo item "★ Limpeza Completa" (menu e Visão geral). Equivalente ao optimize.bat: a janela continua sem admin e, ao clicar, abre `Optimize.exe --full-clean ...` elevado (UAC só nesse momento). Progresso em `App\Logs\limpeza-completa.txt`, resumo no `historico.txt`.
- Temporários (%TEMP% e Windows\Temp, inclusive subpastas; margem de 1 h), caches de navegadores (Chrome/Edge/Brave/Opera/Opera GX) e apps (Spotify, Discord, Steam, Epic, VS Code, Cursor, Obsidian, Streamlabs, Teams), Windows Update Download, Delivery Optimization, WER/dumps, Lixeira, cleanmgr automático (`StateFlags0777` + `/sagerun:777`, sem Downloads/Windows.old/ESD) e Flush DNS.
- Opcionais desmarcados: shaders, DISM StartComponentCleanup, Prefetch (não recomendado).
- "Fechar apps" usa CloseMainWindow e, após 5 s, encerra à força (como o taskkill /f do .bat). Desmarcado: apps abertos são pulados.
- Proteções: nunca segue junctions (remove só o link), pula arquivos em uso, só apaga dentro de pastas com nome de cache/temp/log, bloqueia raiz/Windows/perfil/AppData/Program Files.
- Teste: `Optimize.exe --full-clean-test <saida.txt>` (fixture sintética com junction, arquivo bloqueado e recente) — PASS.
