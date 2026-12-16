# Paridade de limpeza • referência Alpha 24

Inventário estático de Source/Cleaner.cs (Rules), Source/FullClean.cs (Steps e RunWorker), rust/src/cleaner.rs (report, custom) e rust/src/vault.rs (DIRS, AGE, Target). Este retrato é anterior às ampliações da Alpha 25. Nenhuma execução das rotinas de limpeza do Windows. Cobertura de um destino na prévia não prova equivalência de seleção, de autorização ou de remoção.

## Regras de Cleaner.cs

O C# restringe as raízes à unidade C e vincula aplicativos a processos. A regra de cache usual considera 2 dias e as pastas Cache, Code Cache, GPUCache, DawnGraphiteCache e DawnWebGPUCache. O Rust separa a estimativa por idade da lista muito mais restrita de arquivos autorizados para isolamento. A idade de modificação na prévia não substitui as verificações no momento da operação.

| Origem C# | Prévia Rust na Alpha 24 | Isolamento e lacuna |
|---|---|---|
| Chrome e Edge | Default e Profile numérico, 2 dias | Somente Default/Cache/Cache_Data com nomes binários aceitos, 7 dias. Falta Guest Profile na prévia. |
| Opera GX | Raiz local | Faltam Default e as duas raízes em Roaming. Sem isolamento. |
| Discord, PTB e Canary | Três raízes em Roaming | Somente prévia. |
| VS Code, Cursor, GitHub Desktop e Obsidian | Code, Cursor, GitHub Desktop e obsidian em Roaming | Somente prévia. |
| Spotify | Local, Browser e Default | Somente prévia. |
| Steam | htmlcache e perfis Default e Profile numérico | Falta Guest Profile. Somente prévia. |
| Epic Games | Ausente | Faltam webcache e webcache_N, raiz e Default. |
| Streamlabs | slobs-client inclui Code Cache | Inventário mais amplo que a regra C# específica. Sem isolamento. |
| Roblox e Epic Games, logs de 30 dias | Ausente | Manter dados de diagnóstico separados de caches. |
| NVIDIA DXCache, GLCache e D3DSCache | Três raízes, 7 dias | Somente prévia. |
| ShaderCache, GrShaderCache e GraphiteDawnCache | Ausentes como regras explícitas | Chrome, Opera GX, Discord e Steam. Não confundir com DawnGraphiteCache. |
| Temporários de usuário e Windows, 30 dias | Ausentes | C# limita a nomes temporários no primeiro nível e considera instaladores ativos. Não seguir TEMP/TMP arbitrários. |

## Treze operações de FullClean.cs

| Identificador | Correspondência na Alpha 24 e cautela |
|---|---|
| browsers | Parcial. Acrescenta Brave com isolamento Default e Opera Stable com prévia local. Faltam perfis, shaders e cobertura de Roaming. |
| apps | Parcial, conforme tabela. Faltam Teams clássico, CachedData de Code e Cursor e perfis extras. Não há fechamento automático em lote equivalente. |
| shaders | NVIDIA e DirectX na prévia, AMD DxCache e GLCache ausentes. Não replicar a remoção sem idade mínima. |
| temp | Ausente. Varredura recursiva ampla do FullClean difere da regra conservadora de Cleaner.cs. |
| update | Diagnóstico de atualização não esvazia SoftwareDistribution. Sem parada de serviços. |
| delivery | Sem remoção de cache de Otimização de Entrega. |
| reports | Inventário de falhas não remove WER, CrashDumps, LiveKernelReports nem Minidump. |
| recycle | Sem esvaziamento da Lixeira. A quarentena própria é separada. |
| cleanmgr | Sem execução automática de categorias de limpeza do sistema. |
| dism | Verificação e reparo de imagem não equivalem a StartComponentCleanup. |
| dns | Sem limpeza do cache DNS. |
| defrag | Consulta de TRIM não equivale a otimizar o volume. |
| prefetch | Sem remoção. Evitar perda de dados de pré-carregamento. |

## Recursos adicionais e critérios de migração

O Rust também inventaria Claude, CUDA, pip, uv, Cargo, npm, pnpm, Yarn, Electron, Electron Builder, NuGet, node-gyp, Cypress, Go e possíveis instaladores de 90 dias. Regras personalizadas são de leitura. Pacotes reutilizáveis, arquivos de projetos, instaladores e relatórios de falha não são automaticamente descartáveis.

Para cada nova raiz, validar com uma árvore temporária contendo arquivo elegível, arquivo recente, sessão, cookies, credenciais, projeto, exclusão e link. Conferir que a prévia não altera bytes e que um item novo no caminho original impede restauração sobre ele. Testar interrupção de lote após o primeiro movimento, redescoberta em processo independente e segunda restauração recusada. Registrar evidências por versão em ALPHA27.md. Não considerar ações de sistema aptas para migração automática com base apenas nesta matriz.

## Alterações da Alpha 25

| Destino | Escopo autorizado pelo aplicativo |
|---|---|
| Opera GX Stable local, raiz e Default | Prévia e quarentena reversível para Cache/Cache_Data com nomes binários reconhecidos e criação e alteração de pelo menos sete dias. Cofres separados. Exclusão definitiva bloqueada. |
| Opera GX Roaming e perfis Guest reconhecidos | Prévia apenas. |
| Epic Games webcache e webcache numérico, caches de shaders Chromium | Prévia apenas. |
| Logs antigos de Roblox e Epic, arquivos diretos selecionados em Temp local e Windows | Estimativa apenas. Não representa autorização para remoção. |

Os passos de FullClean não foram acionados. A existência de um destino na coleta não garante paridade de remoção. Testes de interrupção e regras constam em ALPHA27.md.
