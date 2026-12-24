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

## Alpha 32 | Cobertura adicional

Prévia somente leitura de AMD DxCache e GLCache (nomes de shader reconhecidos, 7 dias), Teams clássico (formatos Chromium, 2 dias), Code e Cursor CachedData (nomes hexadecimais de 32, 40 e 64 caracteres, 30 dias). Não há novos destinos para quarentena nem remoção. Os totais são estimativas conservadoras.

A lista do lote e cada tentativa de movimentação no cofre verificam chrome.exe, msedge.exe, brave.exe ou opera.exe conforme o perfil. Se o navegador estiver ativo ou o inventário estiver incompleto, a operação é recusada. Feche o navegador por conta própria antes de restaurar. O nome do processo pode gerar bloqueios conservadores, especialmente no Opera. A verificação representa um instante, sem exclusão mútua com a inicialização futura de aplicativos. Verificação de identidade e acesso exclusivo ao arquivo continuam necessárias. A presença do navegador não demonstra autoria de gravações.

## Alpha 45 | Limpeza executável

As linhas anteriores descrevem versões antigas. Situação atual das treze operações de FullClean.cs.

| Identificador | Alpha 45 |
|---|---|
| browsers, apps, shaders | Remoção por grupo com critério de idade. Service Worker e component_crx_cache ficam de fora. |
| temp | Nomes temporários reconhecidos com 30 dias, conforme Cleaner.cs. Sem varredura ampla. |
| recycle | Grupo opcional, desmarcado por padrão. |
| reports | CrashDumps de aplicativos com 30 dias. WER e despejos do sistema pela Limpeza de Disco. |
| update, delivery | Somente pela Limpeza de Disco interativa. Não é equivalente ao esvaziamento direto do C#. |
| cleanmgr | Abertura interativa, sem categorias gravadas no Registro. |
| dism, dns, defrag | Disponíveis em Manutenção com confirmação e elevação. |
| prefetch | Omitido de propósito. |

Diferenças intencionais. O FullClean apaga sem idade mínima e encerra aplicativos. A versão Rust mantém a idade mínima e só pede fechamento normal.

## Alpha 46 | Paridade funcional com FullClean.cs

| Identificador | Alpha 46 |
|---|---|
| update, delivery | Grupos próprios em Limpeza, com permissão de administrador. Substitui a situação da Alpha 45. |
| temp | Também os temporários do Windows, com idade mínima de 1 dia. |
| reports | Relatórios de erro e despejos do sistema em grupos próprios. |
| dism, dns, defrag | Também como grupos de Limpeza. |
| prefetch | Disponível, desmarcado e com aviso de que não é recomendado. |

As treze operações têm equivalente. Continuam as diferenças intencionais: idade mínima, prévia, confirmação e só pedido de fechamento normal. A equivalência de resultado dos grupos do sistema ainda não foi medida, porque nenhum deles foi executado de verdade.

## Alpha 47

Só correções de interface. A situação de paridade é a da Alpha 46.

## Alpha 48

Só correções de uso nas telas de arquivos. A situação de paridade é a da Alpha 46.

## Alpha 49

Tráfego por aplicativo, índice NTFS e SMART completo foram executados com administrador em Windows 10 com SSD NVMe. SMART em discos SATA continua sem teste.

## Alpha 50

Ponto de restauração, prioridade e reinício de aplicativo foram executados na Alpha 49. A volta do plano de energia falhou nela, foi corrigida aqui e executada de verdade, também depois de reabrir o aplicativo.

## Alpha 51

A primeira limpeza real, com dois grupos, foi feita na Alpha 50. A partir da Alpha 51 nenhum grupo vem marcado antes de uma escolha do usuário.
