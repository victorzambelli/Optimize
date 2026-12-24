# Optimize 4.0 Alpha 51 | Validação local

## Segurança comparada com C# 3.1

Revisão estática do C# 3.1. Source/Program.cs linhas 225–239 e OptimizeDialog.cs 23–24 exigem análise, seleção e confirmação com cancelamento padrão na limpeza normal. SafeDeletion.cs 39–58 revalida o arquivo pelo handle exclusivo antes da exclusão sem desfazer. Program.cs 291–292 e DashboardPolish.cs 88 separam a elevação. FullCleanPage.cs 22–31 e 67–81 e FullClean.cs 24, 132–133 e 195–207 incluem um caminho elevado com fechamento de aplicativos e esvaziamento da Lixeira. Não há trava global equivalente. Não executar esses fluxos na validação.

Rust em src/main.rs, vault.rs, maintenance.rs e transfer.rs. Trava marcada na abertura. As dez ações protegidas exigem desbloqueio explícito por tentativa, inclusive após erro de entrada ou cancelamento. Uma trava ausente bloqueia. A confirmação tem Não como padrão. A cópia mostra origem e destino após a escolha, sem arquivo de teste do diálogo, mantém a origem e recusa sobrescrita. A cópia pode herdar permissões diferentes. O bloqueio não impede histórico, auditoria, exportações e arquivos temporários. O executável mantém as ações habilitáveis.

Quarentena exige prévia e revalidação para isolamento, com recuperação sujeita à integridade e ao caminho original livre. Lotes podem terminar parcialmente. Exclusão definitiva e reparos não têm reversão automática. Revisão antes de alterar atalhos e solicitar fechamento. SFC e DISM usam opções fixas com confirmação e elevação sob demanda, inclusive em consultas que podem gravar logs. Sem prova de equivalência integral da identidade e das categorias de limpeza. Consulte PARIDADE.md.

## Aceitação manual em Windows 10 e 11 x64

1. Use duas VMs descartáveis já preparadas, sem dados pessoais, conta padrão e configurações originais. Registre build, escala e resolução. Não altere a máquina em coleta. Verifique o SHA-256 externo antes de extrair em pasta com espaço e acento. Se houver bloqueio, registre e pare sem contornar.
2. Abra sem elevação nem dependências de desenvolvimento. Confira título, navegação, cortes, foco por teclado, proteção ativa e monitor desativado. Em pasta descartável registre 1 KiB, feche, aumente para 5 KiB e reabra. Exija +4 KiB e nenhuma atribuição indevida. Confira minimização, retorno, encerramento e artefatos locais. Não inicie coleta prolongada.
3. Em outra sessão de laboratório interativa, execute o binário de testes compilado da mesma revisão com --ignored --exact tray::interactive_balloon --nocapture. Observe por 20 s. Registre ícone, aceite, evento 1026, texto visível e expiração separadamente. Ausência visual fica inconclusiva. Não altere notificações nem simule pouco espaço real. O teste informativo não valida o alerta integrado de disco.
4. Teste manual de cópia somente com origem descartável. Desbloqueie, escolha destino inexistente e confira os dois caminhos. Pressione Esc ou Não. Exija ausência de destino, origem intacta e proteção reativada.

## Consumo comparativo após a coleta

Na mesma VM e no mesmo estado inicial para cada execução, anote versão, hash e tamanho de EXE e pacote, dependências e build do Windows. Alterne a ordem entre C# 3.1 e Rust. Separe primeira abertura e cinco aberturas seguintes. Meça até painel interativo, não apenas HWND. Aguarde 30 s e amostre a cada 2 s durante 60 s na tela inicial e depois minimizada, sem monitoramento. Registre memória privada, conjunto de trabalho, CPU acumulada e leituras/gravações por processo. Inclua auxiliares identificados e informe os que não puder medir. CPU normalizada em % = 100 × delta de CPU em segundos / (tempo real × processadores lógicos). Repita com leitura de uma árvore sintética idêntica apenas se ambos oferecerem função comparável. Registre mediana e faixa, falhas e dados ausentes. Não execute limpeza nem benchmark de estresse.

## Integrações da Alpha 32.1

Onze verificações adicionais executadas em série no Windows. Inventário de serviços e tarefas, consultas locais, seções de manutenção e sistema, Restart Manager no próprio executável de teste, consulta ao driver NVMe existente, consulta de sensores e inventário de programas. A aprovação verifica o contrato dos relatórios e não garante que o hardware exponha todos os valores. Timeout por espera artificial e dois testes com CIM simulado. O teste manual de balão permanece separado. Desktop privado sem Explorer não oferece uma bandeja independente. Evite enviar avisos para a sessão em uso.

## Alpha 33 | Critérios específicos

Em Comparar pastas, informe origem e destino locais separados e use Integridade. Confirme a identificação de cópia igual, arquivo extra ou ausente, tamanho, tipo e conteúdo divergentes. Pastas vazias não provam uma cópia válida. Verificação inconclusiva diante de erro, cancelamento, sobreposição, arquivo bloqueado ou limite excedido. Até 4096 entradas por lado e 128 MiB lidos para comparação por lado. Até 32 diferenças detalhadas. Os nomes são exatos. Não compara ACL, datas entre as árvores ou fluxos alternativos. A detecção de mudanças por identidade e metadados não substitui um snapshot atômico. Preserve sempre a origem. Sem migração automática ou criação de junctions.

Rede consulta as tabelas locais de interfaces e rotas padrão IPv4/IPv6. Não prova acesso à internet. Ausência de rota e falha de consulta têm estados distintos. O diagnóstico de saúde separa a política do Windows da indicação de TRIM do driver ATA/SATA/NVMe. Habilitado não comprova execução recente. Nenhum comando de descarte é enviado.

Para aceitar integralmente, validar volumes físicos distintos e sistemas de arquivos diferentes, além de drivers sem suporte e adaptadores físicos em outras máquinas. Os resultados locais não substituem as instalações limpas.

## Alpha 34 | Planejamento de cache em modo somente leitura

Em Comparar pastas, clique em Prévia cache com o segundo campo vazio para consultar as onze origens aceitas. Cole a forma exibida com %LOCALAPPDATA% ou o caminho absoluto exato. A origem é resolvida exclusivamente pela lista de caches no LocalAppData confirmado pela API do Windows. No segundo campo informe uma pasta-base local existente, separada dos caches. A proposta usa OptimizeCaches e o nome da ferramenta dentro da base. Nenhuma pasta será criada.

Exclusões explícitas vêm do mesmo arquivo exclusions.txt do Smart Cleaner. Aplicam-se a caminhos exatos e descendentes na origem ou destino. Uma pasta excluída conta uma vez, sem enumerar seus filhos. Itens protegidos são contabilizados separadamente. Raiz excluída, lista inválida, sobreposição, pasta de sistema vedada, item redirecionado, arquivo com múltiplos vínculos, erro ou limite excedido tornam o resultado inconclusivo. O limite é de 4096 entradas da origem e até 24 detalhes. Não há operação de aplicar.

O necessário é a soma dos tamanhos lógicos dos arquivos elegíveis ausentes. Nomes já presentes são conflitos mesmo com tamanho igual e não entram no necessário. Ausência de arquivo de zero bytes continua contando. Uma pasta bloqueada por arquivo impede estimar a subárvore. Espaço disponível é o valor para a conta na pasta-base no instante da consulta. Falha é desconhecida, separada de zero. Não garante espaço físico, permissões de gravação, preservação de fluxos, estabilidade durante a coleta ou configuração do cache pelo aplicativo.

## Alpha 35 | Segurança, inventário e cache do pip

Sistema > Programas e drivers compara nome, fabricante e versão com identificadores temporários de localização declarada no Registro. Uma instalação possível em mais de uma pasta é indício, sujeito a registros antigos e instalações de arquiteturas diferentes. Não comprova arquivos físicos e não autoriza desinstalação. Caminhos não são incluídos no relatório de duplicatas.

Na prévia de cache do pip, confira o estado da variável PIP_CACHE_DIR herdada pelo Optimize. O caminho anterior não é exibido. Configurações de arquivo, opções e outros processos podem divergir. A validação local consultou python -m pip cache dir antes, durante e após redirecionamento em processo de teste com diretórios descartáveis. A aplicação apenas orienta. Nenhum cache foi transferido. O npm instalado protegeu a consulta de cache e não houve validação de redirecionamento do npm.

O fechamento normal aguarda operações protegidas, snapshot, verificações de manutenção e benchmarks. Encerramento forçado e desligamento não são cobertos. Exportações CSV e JSON exigem caminho local válido e usam arquivo temporário exclusivo na pasta escolhida. O nome final só é publicado após a sincronização, sem substituir existentes. Falha abrupta pode deixar um temporário.

A bandeja limita o texto aos alertas recém-ativados. A proteção contra coleta prolongada duplicada usa um objeto temporário da sessão Windows compartilhado pelas versões compatíveis a partir desta revisão. Não abrange versões antigas, scripts externos nem outras sessões. Confira processos e CSV antes de qualquer ensaio futuro.

## Alpha 36 local

Prévia pip em Rust. A leitura é do ambiente herdado pelo processo. Uma divergência entre início e fim da análise invalida a proposta. O retorno hipotético exige o valor proposto exato, inclusive quando a variável não existia antes. Troca e remoção impedem o retorno. Vazio, ausente e já configurado são distintos. Nenhum valor anterior é salvo pelo planejador. O Optimize não monitora edições externas ao processo nem altera a variável. A estimativa da pasta padrão não prova qual cache o pip usa.

## Alpha 37 local

Ensaio opcional de desenvolvimento no Windows com Python 3.12 e pip 25.0.1. Na pasta rust, defina OPTIMIZE_LAB_PYTHON apenas no shell descartável com o caminho absoluto do Python confiável. Rode cargo test --offline --locked pip_lab::roundtrip -- --ignored. O teste consulta pip cache dir em 19 processos filhos sem índice, sem arquivos de configuração do pip e sem copiar dados. Com valor anterior definido e ausente, compara antes, durante e após. Troca, mudança só de caixa e remoção são injetadas entre chamadas e devem impedir retorno. O caminho exibido pode ter caixa normalizada pelo pip. A variável bruta exige igualdade exata. Diretório de ensaio permaneceu vazio. A aplicação segue somente leitura e não requer Python.

Prévia em português corrigida e conferida com escapes Unicode. Na exportação CSV, 40 combinações de prefixos e sinais com risco de interpretação como fórmula receberam apóstrofo. Conferidos texto comum e JSON. Teste do codificador, sem abrir planilha. Permanecem pendentes migração efetiva, ensaio em outro volume e instalações limpas.

## Alpha 38 local

Ao cancelar ou editar origem ou destino, refaça a prévia. A nova análise percorre toda a árvore e lê novamente as exclusões. A aplicação descarta resultados cancelados e recusa regras divergentes na conferência final. A prévia é pontual, sem vigilância contínua da árvore. Nenhum destino é criado pelo planejador.

Ensaios Windows com árvore temporária e cancelamento injetado durante e ao fim da leitura. restart_rechecks_tree verificou 20, 0 e 13 bytes ausentes conforme conflitos e exclusões. changed_rules_in_child usou dois processos e um exclusions.txt descartável, conferiu 11 e 3 bytes e recusou a regra anterior. late_preview_cancel cobre a decisão de descarte, sem automação visual.

Storage Monitor sinaliza lacunas acima de três horas entre o pico de espaço livre e a observação atual no alerta de queda. rapid_drop_gap_coverage usa amostras sintéticas. Não comprova monitoramento por 24 horas.

## Alpha 39 local

Desktop privado Windows, sem troca do desktop em uso. Na Alpha 38 oficial foi exercitada a ajuda da prévia. Para obter um relatório positivo com raiz temporária, uma cópia de laboratório da 38 usou LOCALAPPDATA descartável apenas no planejador. Arquivo de 2048 bytes e mais 240 itens antes do cancelamento. Nova análise, edição da origem, edição do destino e cancelamento conferidos por texto e imagens. Nenhum destino criado. A distribuição mantém a validação da pasta conhecida do Windows.

Alpha 39 de distribuição. Três telas, cinco capturas por tela. Comparação e integridade com arquivos temporários, prévia de cache na ajuda. Após editar cada caminho ou cancelar, o relatório anterior sai do controle usado para exportação. Novo cálculo recompõe o relatório. Comandos enviados à janela isolada, sem ensaio de mouse ou gravação de CSV. O teste de cancelamento rápido verifica o estado final, sem medir o instante exato da interrupção.

Falta validar uma prévia positiva no portátil inalterado em perfil Windows descartável completo e em volume distinto.

## Alpha 40 local

Distribuição. A verificação de integridade recusa arquivos com múltiplos links físicos ou contagem indisponível. A pesquisa aceita ext:zip min:1 max:2 dias:5. Extensão exata sem ponto, sem distinção de caixa. Limites em MiB inteiros inclusivos. max:0 seleciona arquivos vazios. Intervalo invertido, filtro duplicado ou valor inválido mostra ajuda.

Laboratório exclusivo de testes. Em Windows com TEMP local descartável execute cargo test --locked --offline migration_lab:: -- --test-threads=1. Cada caso cria uma raiz nova OptimizeDiscard e duas árvores fixas. Nenhum argumento seleciona pastas externas. O plano mantém arquivos de origem e diretórios abertos e limita a seleção a 32 arquivos e 1 MiB. Não cria subpastas na execução. Recusa caminhos externos, nomes repetidos, links e alvos existentes. Cria cada cópia com exclusividade e remoção ao fechar o identificador. Compara bytes pelos identificadores antes de reverter. A reversão não apaga por caminho. As origens sintéticas, pastas da fixture e sentinelas ficam em TEMP para conferência.

Windows local. Três arquivos com 65545 bytes no total, incluindo vazio e arquivo acima de 64 KiB. Alteração simulada do conteúdo detectada. Quatro cancelamentos injetados, conflito criado depois do plano, segunda execução e saída de filho com código 67 sem destrutores Rust. As cópias temporárias desapareceram e permaneceram a origem e os itens alheios. Não houve queda de energia, teste entre volumes, publicação de cópias permanentes ou troca de configuração. A interface continua em prévia.

Regressão focada. rejects_shared_backing, transfer_integrity_fixture, refuse_links_and_parent_collisions, search_range_and_extension, search_disposable_tree e search_filters_reject_invalid_values.

Cinco testes finais do laboratório aprovados. Regras explícitas de origem e destino, nome protegido e divergência de regras bloqueiam a seleção ou execução. Espaço consultado no volume temporário. Indisponível, zero, insuficiente por um byte e limite exato também injetados. Saldo lógico não garante alocação física. Falta vincular a seleção ao inventário completo da prévia e validar volumes distintos.

## Alpha 41 local

Distribuição. Pesquisa por modificação recente com ultimas:24, em horas inteiras positivas. Combine com ext:zip min:1 max:500 ou dias:1 ultimas:48. As duas extremidades são inclusivas. Datas futuras são ignoradas. Data de modificação não identifica o processo nem prova uso.

Laboratório Windows. Em TEMP local descartável, cargo test --locked --offline migration_lab:: -- --test-threads=1. O mesmo percurso usado pela prévia fornece os arquivos elegíveis ausentes ao laboratório, mesmo além dos 24 detalhes visíveis. Em produção a prévia continua lendo metadados. Apenas nos testes guardamos até 32 arquivos e 1 MiB de conteúdo temporariamente na memória. O laboratório exige as subpastas de destino já preparadas.

Ao preparar o lote, releia as regras e o inventário, compare identidade, tamanho, dados e metadados e mantenha as origens abertas exclusivamente. Recusar substituição por arquivo de bytes idênticos, regravação de mesmo tamanho e horário, alteração das exclusões, novo arquivo elegível e conflito. Na execução com destino criado por terceiro após a preparação, exigir preservação do terceiro e reversão dos itens anteriores. Assegurar que arquivos protegidos e excluídos não participem. Em teste com 26 arquivos e 65568 bytes, conferir e reverter todos. A verificação cobre os itens selecionados e não congela a árvore inteira.

Ainda sem cópia persistente, recuperação posterior ao fechamento, troca de configuração ou validação entre volumes. A interface continua em prévia.

## Alpha 42 local

Storage Monitor mostra o número de faixas horárias com medições, as faixas sem dados e o maior intervalo entre registros retidos. A contagem inclui as horas inicial e final. A consolidação por hora não comprova coleta contínua. coverage_retained_buckets usa horários simulados e verifica amostras repetidas, fora de ordem, ausentes e limites de hora. Nenhum ensaio nativo de 24 horas foi iniciado.

Laboratório exclusivo de testes no Windows. Na pasta rust, com TEMP descartável local em NTFS, execute cargo test --locked --offline return_and_resume refuse_unowned closed_writer_conflicts coverage_retained_buckets -- --test-threads=1. Cada escritor cria uma árvore própria e encerra. Um supervisor guarda o registro original em memória. Em outro processo, o registro em disco precisa coincidir com o recebido por canal privado. Caminhos são fixos na fixture. São conferidos diretórios, IDs de volume e arquivo, atributos, datas, tamanho, fluxos, links e conteúdo esperado dos três arquivos sintéticos. A conferência precede qualquer retorno. Cada cópia é renomeada pelo identificador aberto para a pasta return sem sobrescrever. A origem permanece no lugar.

Retorno normal, repetição e retomada após saída do processo com código 67 depois do primeiro arquivo. Recusas antes da devolução por alteração de conteúdo, identidade trocada, item nos dois locais, ausência, link físico, registro adulterado e fluxo adicional. Após interrupção, alteração da origem, alteração de cópia devolvida, substituição no destino ou arquivo ocupado bloqueiam a retomada. Fixtures e registros sintéticos permanecem no temporário.

Não há restauração autônoma após perda do supervisor, queda de energia ou reinício do Windows. Ainda faltam confiança persistente no registro, recuperação de cópia incompleta e validação entre volumes. Nenhum código de recuperação do laboratório é incluído no portátil. A migração permanece em prévia.

## Alpha 43 local

Storage Monitor. Saldo de espaço livre entre o primeiro e o último registro retido dentro das 24 horas anteriores à medição atual. Informa duração observada, ganho ou perda e lacunas superiores a três horas. Uma amostra ou ordem inválida deixa o saldo indisponível. recent_balance_limits usa séries sintéticas. Não valida o ensaio de 24 horas.

Laboratório em NTFS descartável. Execute cargo test --offline --locked incomplete_creation offline_recovery refuse_offline_drift -- --test-threads=1. O escritor grava o recibo local e sincroniza uma referência em TEMP fora da raiz do lote. A renomeação exclusiva para OptWitness-<identificador>.receipt conclui o protocolo. O processo de retorno precisa somente do identificador do lote no modo de laboratório independente. Confere a referência, o registro local e a árvore antes de mover cópias para return. Não limpa restos inconclusivos. Não aceitar registros externos fornecidos por usuários.

Saídas de processo injetadas após 4096 bytes, primeiro arquivo, lote completo, recibo vazio, recibo parcial, recibo completo antes da confirmação e referência parcial. Conferidos destino inalterado, origem e sentinela. Após confirmação, retorno interrompido, retomado e repetido. Recusas com recibo ou referência truncados, referência de outro lote, troca e alteração de arquivo. Ensaio adicional com escritor e shell já encerrados, três pares conferidos por SHA-256.

A referência externa é um pressuposto de confiança do laboratório. Não protege contra escrita coordenada nos dois registros por quem tenha acesso à conta. Não houve reinício, falha elétrica ou ensaio entre volumes. O identificador ainda precisa ser conhecido. As árvores e referências de teste permanecem em TEMP. Somente a prévia de migração está disponível no portátil.

## Alpha 44 local

Processos. Atualize Sensores e depois Processos. Consulte ? para ajuda. Exemplo de filtro combinado em MiB — dedicada>=512 compartilhada=? ordem:dedicada. Um valor só é somado quando todos os adaptadores informados têm a métrica. Uma leitura ausente, soma fora de faixa, identidade divergente ou amostra de GPU com 60 segundos ou mais fica indisponível. Zero continua sendo um valor medido. Os seis testes de filtros e memória usam dados sintéticos. Não comprovam a precisão dos contadores de uma GPU física.

Em laboratório Windows, cargo test --offline --locked -- authenticated_batch incomplete_creation keyed_recovery refuse_keyed_drift return_and_resume refuse_unowned closed_writer_conflicts --test-threads=1. O controlador cria uma chave aleatória de 32 bytes por execução com Windows CNG. A referência inclui HMAC-SHA-256 do identificador do lote e do registro com separação de domínio. A chave chega aos processos de teste por canal de entrada e não é salva em disco. Os ensaios anteriores offline_recovery e refuse_offline_drift foram substituídos por keyed_recovery e refuse_keyed_drift. Desde esta revisão, o identificador sozinho não autoriza retorno.

Sete testes passaram com processos Windows e arquivos descartáveis. Recusados chave ausente, chave incorreta, registro legado sem autenticação e substituição acompanhada de reescrita dos dois registros. Não há proteção contra comprometimento do controlador ou acesso à chave. A perda do controlador impede o retorno. Falta uma referência confiável disponível após reinício. A recuperação continua ausente da distribuição, com a migração somente em prévia.

## Alpha 45 local

Limpeza. Analisar monta a prévia por grupo, marque os grupos, desmarque Bloquear alterações e escolha Limpar selecionados. A remoção é definitiva e a confirmação tem Não como padrão. A prévia vale por 10 minutos e é consumida pela execução. Cada arquivo é reaberto com exclusividade e precisa ter a mesma identidade, tamanho e datas. Confira que cookies, arquivos recentes, grupos não marcados e caches de aplicativos abertos permanecem. O espaço informado é o alocado, com o espaço livre antes e depois.

Fechar e reabrir apps envia o fechamento normal a um aplicativo reconhecido com uma única janela, espera até 12 segundos e nunca encerra à força. O ensaio usa o próprio Optimize como alvo em desktop privado. Falta conferir com navegadores reais.

Manutenção. Limpar componentes usa DISM StartComponentCleanup sem ResetBase. Limpeza de Disco abre o cleanmgr interativo. Otimizar unidade C e Limpar cache DNS pedem confirmação e elevação. Somente o texto da confirmação do DISM foi ensaiado. Nenhuma dessas ações foi executada no Windows em uso.

Storage Monitor. Registre uma pasta duas vezes. Onde cresceu segue a subpasta que explica ao menos 60% do aumento, até quatro níveis. A lista de arquivos usa datas registradas. Com pastas sem leitura, a comparação detalhada continua e exclui os caminhos cujo acesso mudou. A trajetória guarda a última medição de cada dia UTC, até 90 dias. Os indícios de processo mostram quem mantém o arquivo aberto e quanto cada processo gravou no total, sem provar autoria.

O NTFS só atualiza a listagem quando o arquivo é fechado. Os 2000 arquivos mais recentes e os 512 maiores são consultados de novo. Um arquivo aberto fora desses grupos ainda pode aparecer menor do que é.

O detalhe fica em um arquivo .v3 ao lado do .v2, que não mudou de formato. Um detalhe inválido é preservado, e o de outra análise não é comparado.

## Alpha 46 local

| Recurso | Verificado neste computador | Falta |
|---|---|---|
| Espaço detalhado, assinaturas, planos (lista), histórico de rede, limites térmicos | Leitura real | Conferir em Windows 10 e 11 limpos |
| Teste de conexão | Só 127.0.0.1 | Endereços externos |
| Inicialização pelo Registro | Chave descartável criada e apagada pelo teste | Entrada real |
| Reiniciar app, prioridade, trocar plano | Recusas e regras | Execução real |
| Benchmark de GPU | Dispositivo de software WARP | GPU física |
| Auxiliar administrativo | Protocolo, cancelamento e recusas, sem elevação | UAC real: SMART SATA, NTFS, tráfego por aplicativo, grupos do sistema |
| Limpeza de usuário | 41 itens sintéticos, 12,4 MiB | Dados reais |
| Inglês, preferências, widget, layout em 888x700 | Desktop privado, com reabertura | Uso visual por pessoa |

Limites: entradas de inicialização do computador inteiro são somente leitura. Nomes vindos do Windows e de programas não são traduzidos. A migração de caches continua somente em prévia.

## Alpha 47 local

| Correção | Verificado |
|---|---|
| Fila de telas durante o carregamento | Ensaio com janela real em desktop privado e teste de regra. Operações que alteram algo não entram na fila. |
| Rede sem camadas internas | Leitura real, de 27 para 8 adaptadores, com o físico primeiro |
| Widget no canto inferior direito | Teste de posição |
| Rótulos, tema e estados | Ensaios em português e inglês, 888x700 |

A Alpha 46 passou por uso visual em sessão real nas telas de leitura, na prévia da Limpeza com dados reais, em Preferências e no widget. Nada foi removido.

## Alpha 48 local

| Correção | Verificado |
|---|---|
| Mapa em janela própria, tema e idioma | Ensaio em desktop privado, com outra tela aberta ao mesmo tempo e troca de mapa |
| Duplicados em grupos | Teste com cópias, links físicos e arquivos parecidos |
| Erros de filtro em Buscar | Teste dos seis tipos de erro |
| Aviso de Comparar | Ensaio em português e inglês |

Duplicados para em 100 cópias ou 4 GiB lidos e avisa que a análise é parcial. O espaço informado é o tamanho lógico das cópias.

## Alpha 49 local

| Item | Verificado |
|---|---|
| Canal com o auxiliar | Teste com pausa e processo real sem elevação. A falha da Alpha 48 foi reproduzida antes da correção |
| Tráfego por aplicativo | Com administrador, 10 s, sete processos com nome e bytes |
| Índice NTFS | Com administrador, 1,12 milhão de arquivos e diário de alterações |
| SMART completo | Com administrador, disco NVMe. Sem disco SATA para testar |
| Pastas apagadas no diário | Teste com registros sintéticos |

## Alpha 50 local

| Item | Verificado |
|---|---|
| Lista de planos | Testes da ordem, dos planos lembrados e da confirmação do mesmo plano. Ida e volta reais na seção seguinte |
| Aviso de proteção desligada | Teste contra o estado real do Windows. O texto do aviso não foi visto na tela, pois a proteção está ligada |
| Última criação de ponto | Consulta real em Manutenção |
| Recusas em Processos | Teste com PID inexistente, próprio, do sistema e programa do Windows |

### Energia, teste real na Alpha 50

Notebook com Windows 10 e Modern Standby, com autorização. Alto desempenho para Equilibrado, fechamento do Optimize, nova abertura e volta para Alto desempenho, tudo pelo Optimize e conferido com powercfg e eventos do Windows. Logo após a troca, powercfg /list também deixou de mostrar o plano anterior. Os planos vistos na troca ficam em preferences.txt.

### Limpeza, primeiro teste real na Alpha 50

Notebook com Windows 10, com autorização para dois grupos. Edge com 1.094 itens e GitHub Desktop com 16. Removidos 1.110 de 1.110, 137,7 MiB em disco, nenhum ignorado. O inventário antes e depois mostrou remoções só em pastas de cache, nenhum item com menos de dois dias e nenhum outro arquivo alterado. Cookies, senhas, histórico e preferências do Edge continuaram presentes. Os dois programas abriram depois. Grupos de administrador, Lixeira e Fechar e reabrir apps não foram executados.

## Alpha 51 local

| Item | Verificado |
|---|---|
| Marcação dos grupos | Teste da regra e ensaio com dados sintéticos. Sem escolha anterior nada vem marcado |
| Pastas paradas em temporários | Teste com pasta antiga, mista, pequena, excluída e cancelamento. Nenhuma remoção |

Correção de registro: os ensaios de interface em português e inglês citados para as Alphas 49 e 50 usaram um executável da Alpha 48. Foram refeitos na Alpha 51, com a versão conferida, sem erros. Suíte e smoke test das versões anteriores usaram os executáveis corretos.

### Limpeza, segundo teste real na Alpha 51

Chrome e Steam aprovados. A Steam foi fechada antes pelo comando dela. Removidos 2.122 de 2.122 itens, 279,1 MiB em disco, só em pastas de cache. A Steam reabriu com a conta conectada, e jogos instalados e dados de usuário mantiveram a mesma contagem. O Chrome foi aberto entre a prévia e a execução, e os 573 itens dele foram ignorados. Fechar e reabrir apps não inclui a Steam.

Em seguida, Fechar e reabrir apps foi executado com o Chrome aberto em uma janela. O navegador encerrou normalmente, 486 de 486 itens saíram, 306,3 MiB em disco, e ele voltou a abrir. As abas dependem da configuração do navegador e não são restauradas pelo Optimize.
