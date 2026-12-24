# Optimize 4.0 Alpha 51 • Windows x64

Protótipo Rust em paralelo à versão 3.1. O executável portátil é Optimize-4-alpha51.exe. Não exige serviço, conta ou instalação de driver. Não transmite dados. Alguns diagnósticos abrem o Windows PowerShell sem janela e sem perfil, com consultas locais fixas. As métricas do processo principal não incluem esses processos filhos.

## Validação portátil

Consulte LONGRUN.md para testar a continuidade entre processos. A projeção recomeça após lacunas maiores que três horas. Esta pré-candidata não substitui o C# 3.1.

## Limpeza desde a Alpha 25

Consulte PARIDADE.md antes de comparar com a versão C#. O Opera GX aceita isolamento reversível nos dois caminhos locais Cache/Cache_Data, na raiz e em Default. O cofre identifica cada perfil separadamente. A exclusão permanente do Opera GX está bloqueada. A quarentena não libera espaço. As demais novas categorias são apenas para revisão.

## Filtros e monitoramento

Em Processos, digite ? no filtro para ajuda. Exemplo: ram>=512 gpu>=5 escrita>=1 ordem:escrita. RAM em MiB, GPU em %, escrita de E/S em MiB/s incluindo rede. gpu=0 exige medição zero e gpu=? exige ausência. Para GPU abra Sensores e depois Processos em menos de 60 s. Para escrita atualize Processos duas vezes ou ative Ao vivo. Filtros usam valores antes do arredondamento. Consulte LONGRUN.md para validação e limitações.

## Operação

- Em Inicialização, copie o nome completo de um atalho listado, incluindo .lnk, e clique em Revisar atalho. A prévia indica se o atalho será pausado ou restaurado. Confira o nome, desmarque Bloquear alterações e escolha Aplicar alteração em até dois minutos. A confirmação inicia em Não.
- Somente atalhos da pasta Inicializar da conta atual em disco local. Nomes ASCII de até 78 caracteres, arquivos de até 1 MiB, sem links adicionais ou fluxos alternativos. A pausa move o item para %LOCALAPPDATA%\Optimize4\Startup no mesmo volume. Preserve essa pasta para restaurar. O Optimize confere identidade e metadados, sem autenticar o conteúdo ou o destino do atalho. Restaure apenas atalhos conhecidos. O programa não executa o atalho e não altera o Registro. Outros mecanismos podem iniciar o mesmo aplicativo.

- Em Processos, informe um PID ou o caminho completo do arquivo no segundo campo. Assinatura digital verifica a assinatura Authenticode incorporada do arquivo em disco em uma unidade fixa local. O resultado depende da política de confiança do Windows e do cache local. Não consulta revogação online ou catálogos externos. Um PID pode ser reutilizado entre consultas.
- Arquivo em uso consulta o Restart Manager sem solicitar encerramento. Ao informar um PID, a consulta procura quem usa o executável daquele processo. A lista pode ser parcial e requer uma sessão do Windows que permita criar a consulta. Execute os testes de integração na sessão normal do Windows.

- Saúde dos discos consulta a página SMART de controladores NVMe por IOCTL_STORAGE_QUERY_PROPERTY, sem acesso de gravação. A busca cobre PhysicalDrive0 a PhysicalDrive31. Use os dados como indicadores do controlador. Desgaste não representa uma previsão de falha. Entradas no log e erros de mídia são contadores diferentes. A leitura pode ficar indisponível em drivers sem suporte, RAID ou adaptadores USB.
- Sistema lista módulos de memória, placa-mãe, BIOS, vídeo, monitores e até 40 dispositivos por barramento PCI e USB. A disponibilidade depende dos provedores do Windows.

O Smart Cleaner lista os dez maiores caches de desenvolvimento acessíveis pelas regras locais. Esses tamanhos são uma fotografia do uso atual. A lista não autoriza remoção de pacotes.

Na pasta do SDK .NET com 5.578 arquivos, a mediana de cinco varreduras após aquecimento foi de 67,13 ms com uma thread e 55,33 ms com quatro. Na árvore menor de 212 arquivos os tempos foram praticamente iguais. O resultado depende do armazenamento e da distribuição das pastas.

- Rede guarda até 32 amostras por adaptador na memória e associa conexões a executáveis por PID quando possível. O PID pode ser reutilizado entre consultas. Os totais são por adaptador e incluem tráfego local. Desconexões observadas e reinícios de contador interrompem a série.
- Sensores calcula mínimo, média e máximo da sessão. Acima de 90 °C exibe um aviso indicativo. O limite real depende do componente. A disponibilidade depende dos provedores locais.

- **Manutenção** abre o diagnóstico local. A tela oferece consultas a eventos de atualização, indicadores de reinicialização, dumps recentes (só metadados), energia, pontos de restauração e TRIM conforme permissões. Verificar SFC usa /verifyonly. Verificar DISM usa /CheckHealth. Os botões de reparo exigem desbloqueio e confirmação. Reparar SFC executa /scannow. Reparar DISM usa /RestoreHealth /LimitAccess /NoRestart e pode falhar se faltar uma fonte local. A elevação é solicitada apenas para a ferramenta escolhida. O Optimize aguarda o processo e indica seu código de saída e caminho do log. Reparos podem alterar o sistema sem reversão pelo aplicativo.
- **Histórico** está em Manutenção. Registra até 200 eventos em %LOCALAPPDATA%\Optimize4\Audit sem remoção automática. Guarda horário UTC, ação e estado resumido para snapshots, diagnósticos de manutenção, benchmark, cópia e ações de quarentena. Registrada indica execução, sem certificar o resultado. O conteúdo dos relatórios e caminhos dos arquivos não entram no histórico de operações. Os snapshots mantêm seu histórico separado.
- Testes administrativos cobrem a seleção fixa de comandos, presença dos executáveis, interpretação dos códigos e bloqueio de reparos. Não exercitam a execução elevada.

- **Exclusão definitiva individual**. Em Quarentena, cole o caminho original de um item já isolado na central e escolha Revisar exclusão. Confira o item e os bytes lógicos. Desmarque Bloquear alterações e clique em Excluir item em até 60 segundos. A caixa de confirmação inicia em Não. Esta operação é irreversível e não usa a Lixeira. A cópia isolada é excluída pelo identificador aberto. Um arquivo recriado no caminho original permanece intacto.
- A operação recusa itens antigos da Alpha 2 fora da central, caminhos protegidos, fluxos adicionais, vínculos múltiplos e alterações detectadas na identidade, tamanho ou datas. Não há hash de conteúdo nem garantia contra manipulação deliberada dos metadados. O espaço físico recuperado pode diferir do tamanho lógico.
- O relatório de snapshots compara a variação líquida da pasta e a do espaço livre na unidade. Se a leitura da pasta estiver incompleta, apenas a variação do espaço livre é mostrada e a última referência válida é mantida.

- Em Smart Cleaner, abra Prévia do lote para conferir até 12 arquivos antigos do cache padrão de Chrome, Edge ou Brave. Feche o navegador, revise todos os caminhos, marque somente os números desejados, desmarque Bloquear alterações e clique em Isolar lote em até dois minutos. Cada item é revalidado. O resultado informa sucessos e recusas. A operação preserva os bytes em quarentena e não recupera espaço. Para escolher um único item, use Verificar arquivo.
- Desfazer lote atua no último lote bem-sucedido desta sessão. Em caso de conflito, o arquivo novo é preservado e o item antigo fica na quarentena. Depois de fechar o programa ou isolar outro lote, restaure itens anteriores individualmente pelo caminho original.
- Em Comparar pastas, cole dois caminhos completos e clique em Comparar. O relatório compara os tamanhos lógicos agrupados por nome de subpasta imediata, sem verificar igualdade de conteúdo.

- Buscar arquivos aceita um trecho do nome e filtros opcionais, por exemplo .zip min:100 dias:30 para localizar arquivos com pelo menos 100 MiB modificados há 30 dias ou mais. Limite de 100 resultados.
- Smart Cleaner mostra até 12 caminhos para verificação individual e um inventário de possíveis instaladores antigos em Downloads. Instaladores não são candidatos à quarentena.

- Use **Ao vivo** na visão geral, nos processos, sensores e rede. Escolha 2, 5, 10 ou 30 segundos. Consultas em execução não se sobrepõem. A filtragem local afeta também as exportações. Zerar amostras reinicia as estatísticas da tela atual. Os gráficos guardam as 60 últimas amostras da sessão. A CPU de cada processo exige duas consultas. E/S inclui dispositivos e rede.
- Cole uma pasta local no campo superior ou selecione Pasta. Explorar pasta soma tamanhos lógicos. Arquivos esparsos, comprimidos e hard links podem distorcer a ocupação física. O mapa abre em outra janela. Clique numa pasta para entrar e use Backspace ou botão direito para voltar. Feche a janela para liberar o painel. Duplicados confirma o fluxo principal byte a byte e limita leituras. Não use o resultado como autorização para apagar.
- **Registrar snapshot** compara as subpastas imediatas. Repita com a mesma grafia. Escolha 15, 30, 60 ou 120 minutos e ative **Monitorar** e minimize para acompanhar enquanto esta tela ficar aberta. Mudar de tela ou caminho desliga a agenda. Fechar encerra o programa. A bandeja mostra o espaço livre após a atualização. O Windows recebe uma solicitação de aviso quando há menos de 10% livre ou uma queda de pelo menos 2 GiB em até 24 horas em relação ao maior valor retido na janela. Alertas repetidos são agrupados até a condição desaparecer. A exibição depende das configurações do Windows. O valor é da unidade inteira. A previsão linear usa pelo menos 3 medições em 24 horas e a variação do espaço livre da unidade inteira.
- O histórico local em %LOCALAPPDATA%\Optimize4\History contém nomes e caminhos em texto simples, última distribuição por pasta, até 30 medições por raiz e identificadores dos dez maiores arquivos. Recriações são indícios. Uma análise incompleta salva apenas o espaço livre em arquivo .space, preservando a referência de pastas. Prefira uma pasta acessível em vez da raiz protegida do Windows.
- **Smart Cleaner** estima tamanhos por idade. A prévia não é uma lista de exclusão automática. Bloquear alterações protege a cópia e as renomeações. Não impede histórico, exportações e arquivos temporários do benchmark.
- Para isolamento experimental, feche o navegador, cole o caminho completo de um arquivo do cache padrão de Chrome, Edge ou Brave, clique em Verificar arquivo e leia a prévia. Somente nomes binários específicos com criação e alteração há pelo menos 7 dias. Desmarque Bloquear alterações e confirme Isolar cache em até 120 segundos. O arquivo é movido para %LOCALAPPDATA%\Optimize4\Vault, separado por navegador. A tela Quarentena lista os caminhos originais. **Não libera espaço e não é backup**. O navegador pode recriar o nome original. Restaurar cache usa o caminho original e recusa sobrescrita ou identidade divergente.
- **Cópia verificada** aceita um arquivo local regular de até 2 GiB. Cole a origem, desmarque o bloqueio e escolha um nome novo. A cópia herda permissões do destino. O programa verifica byte a byte e mantém a origem. Não migra diretórios ou junctions.
- **Benchmark** usa CPU em uma thread, memória e um arquivo temporário de 8 MiB. Não representa a taxa física sustentada do SSD. Compare na mesma sessão. CSV e JSON exportam linhas do relatório exibido, que podem conter nomes privados. Não sobrescrevem arquivos existentes.
- Os inventários de Registro, serviços, tarefas e saúde dos discos são diagnósticos. Temperatura, SMART e GPU dependem de driver e permissões. Sensores externos requerem um provedor WMI já disponível. Não interprete ausência de dados como diagnóstico positivo.

## Desenvolvimento

Rust estável Windows x64, testado com 1.100.1 GNU. Dentro de rust execute cargo test --locked -- --include-ignored, cargo build --release --locked e o teste smoke.ps1 no PowerShell. A primeira resolução de dependências requer rede. Com cache preenchido, acrescente --offline antes de --. O teste de interface inicia uma instância isolada, abre o mapa e aciona a mensagem do timer sem esperar uma hora. Usa histórico próprio em %TEMP%\OptimizeTest-*.

A interface usa Win32 e windows-sys (MIT ou Apache-2.0). A escolha reduz dependências. Slint e egui ainda precisam de comparação de desempenho, acessibilidade, licenciamento e suporte a DPI. O aplicativo não está assinado nem pronto para substituir a edição estável.

## Pendências para lançamento

- Executar em máquina descartável os reparos do Windows, os grupos de limpeza que pedem administrador e a Lixeira. A limpeza de Chrome, Edge, Steam e GitHub Desktop já foi executada em um notebook com Windows 10.
- Validar a migração completa de caches, que continua somente em prévia. Explorar pasta, Comparar pastas e Registrar snapshot usam até quatro threads a partir de 16 pastas pendentes.
- Validar sensores, SMART SATA, índice NTFS, tráfego por aplicativo e benchmark de GPU em hardware real e com outros drivers.
- Completar testes de longa duração, instalação portátil limpa e validação em outros computadores antes da publicação.

## Validação local • dezembro de 2026

Na Alpha 26 foram 131 testes, incluindo consultas locais e casos de isolamento, arquivos em uso, nomes protegidos, recusa de sobrescrita e exclusões. Use %LOCALAPPDATA%\Optimize4\exclusions.txt em UTF-8 com um caminho local absoluto por linha, máximo de 256 linhas úteis e 64 KiB. A lista protege a análise de caches e a operação de isolamento. Uma restauração ainda pode ser feita.

Três aberturas alternadas, janela oculta em Windows x64. Medianas do processo principal após quatro segundos e tempo até WaitForInputIdle. Diretórios de ambiente temporários. Os executáveis têm escopos diferentes.

| Edição | Memória residente | Fila inicial ociosa |
| --- | ---: | ---: |
| C# 3.1 autocontido | 99,13 MiB | 391 ms |
| Rust Alpha 24 | 9,04 MiB | 38 ms |

WaitForInputIdle não mede a exibição do primeiro relatório. Não inclui processos filhos ou carga contínua. A agenda foi simulada, sem ensaio de 24 horas. A portabilidade do executável não implica que o histórico viaje com ele: dados locais ficam em LocalAppData.

## Resumo do incidente

Em Registrar snapshot, compare duas análises completas da mesma pasta. O relatório mostra duração, variação do espaço livre da unidade, variação lógica na raiz analisada, maiores aumentos de subpastas e crescimento dos arquivos que permaneceram entre os dez maiores, no mesmo caminho e com a mesma data de criação. A identificação é heurística. Diretórios e arquivos podem se sobrepor. Não some as duas listas. Contadores de E/S de processos não provam autoria de escrita. O formato .v2 mantém impressões dos caminhos e tamanhos e pode ler a última referência .dat da versão anterior sem sobrescrevê-la.

Rede sinaliza aumento de erros e descartes locais entre consultas. Isso não mede perda de pacotes na internet.

## Evidências da bandeja

O monitor reconhece os eventos de exibição e clique informados pelo Windows. A ausência desses eventos não demonstra que o usuário viu o alerta. O teste manual interativo de desenvolvimento usa uma mensagem informativa isolada, sem provocar falta de espaço. A consulta monitor-status.ps1 acompanha o CSV nativo sem iniciar outra coleta. Consulte LONGRUN.md.

## Verificação após transferência

Em Comparar pastas, use o campo superior para a origem e o inferior para o destino. Comparar exibe o resumo de ocupação. Integridade compara os arquivos byte a byte sem alterar as pastas. Consulte ACEITACAO.md para limites e interpretação da rede e do TRIM.

## Prévia de migração de caches

Em Comparar pastas, deixe o destino vazio e clique em Prévia cache para ver as origens aceitas. Informe o cache local acima e uma pasta-base existente abaixo. A prévia usa as exclusões do Smart Cleaner e aponta conflitos. Não copia, reconfigura ou cria diretórios. Consulte ACEITACAO.md.

## Inventário de programas

Em Sistema > Programas e drivers, as possíveis duplicatas exigem nome, fabricante e versão coincidentes e locais declarados diferentes. O relatório mantém os caminhos privados. Consulte ACEITACAO.md para limites da prévia do pip, exportação e coleta.

## Limpeza e Storage Monitor na Alpha 45

Limpeza remove os grupos escolhidos após prévia e confirmação. Registrar snapshot aponta o caminho que cresceu, os arquivos novos ou alterados, a trajetória de até 90 dias e indícios de processo. Os limites estão em ACEITACAO.md e a comparação com a 3.1 em PARIDADE.md.

## Correções da Alpha 51

- Limpeza só marca grupos escolhidos por você, nesta sessão ou na última limpeza confirmada. Um aplicativo que acabou de ser fechado não é mais marcado sozinho.
- A prévia lista até cinco pastas de temporários com pelo menos 100 MiB e sem arquivos novos há uma semana. É só para revisão. O Optimize não apaga essas pastas.

## Correções da Alpha 50

- Planos de energia lembra os planos vistos na troca, porque em notebooks com Modern Standby o Windows pode esconder o plano anterior. Depois de trocar, indica o número para desfazer, mesmo se o Optimize for reaberto.
- Criar ponto avisa antes quando a Proteção do Sistema parece desligada.
- Manutenção mostra a última criação de ponto de restauração registrada, o estado da proteção e o nome do plano de energia.
- Processos explica por que recusou uma prioridade ou um reinício.

## Correções da Alpha 49

- Tarefas de administrador esperam o auxiliar terminar. Antes, qualquer pausa na resposta era tomada como encerramento e o resultado se perdia.
- Falha do auxiliar mostra o código de saída, a duração e o erro interno, quando houver.
- Tráfego por app conta cada conexão recusada uma vez.
- O índice NTFS soma a atividade de pastas apagadas na pasta que ainda existe acima delas.
- Botões de ação avisam quando outra operação está em andamento.

## Correções da Alpha 48

- O mapa de espaço abre em janela própria e as outras telas continuam livres. Um novo mapa substitui o anterior. Ele segue o tema e o idioma.
- Duplicados reúne as cópias iguais em um só grupo, mostra o tamanho legível e o espaço ocupado pelas cópias, dos maiores para os menores.
- Buscar aponta o filtro errado e como corrigir.
- Comparar avisa que usa só tamanhos e indica Integridade para conferir o conteúdo.
- A barra de título acompanha a troca de tema.

## Correções da Alpha 47

- Um clique em outra tela durante um carregamento curto entra na fila e abre em seguida. Nas demais operações o rodapé pede para aguardar.
- Rede mostra primeiro os adaptadores físicos e omite as camadas internas do Windows, que repetem o mesmo tráfego.
- O widget abre no canto inferior direito, sem cobrir os botões da janela. A posição escolhida continua valendo.
- Botões sem clarão branco, rótulo Ocultar módulo inteiro, tema atualizado em Preferências e estados do Windows em português.

## Novidades da Alpha 46

Cada painel ganhou uma segunda linha de ações.

- **Explorar pasta**: Detalhar espaço mostra o espaço alocado, os tipos de arquivo e até 1.000 maiores arquivos, com filtro por nome ou extensão. Abrir no Explorer mostra o item. Ler índice NTFS lê a tabela de arquivos e o diário de alterações, com permissão de administrador e sem gravar nada.
- **Processos**: reiniciar um aplicativo comum pelo fechamento normal, trocar a prioridade até ele encerrar e conferir as assinaturas dos programas em execução.
- **Inicialização**: além dos atalhos, ativa ou desativa entradas do Registro da conta atual com a mesma marca do Gerenciador de Tarefas, sem apagar a entrada. Entradas do computador inteiro são somente leitura.
- **Sistema**: lista e troca o plano de energia. **Manutenção**: cria ponto de restauração e abre as janelas de restauração e proteção do Windows.
- **Rede**: teste de conexão só para o endereço informado, tráfego TCP por aplicativo em 10 segundos (administrador) e histórico local de até 60 dias. UDP e QUIC não entram.
- **Saúde dos discos**: SMART completo de discos SATA com permissão de administrador. **Benchmark**: teste curto de GPU em Direct3D 11 e limites térmicos. O teste não começa quando o Windows sinaliza limitação.
- **Limpeza**: grupos do sistema (temporários, cache do Windows Update, Otimização de Entrega, relatórios, despejos, componentes, DNS, otimização da unidade), desmarcados por padrão.
- **Preferências**: idioma português ou inglês, tema, cor, texto maior, módulos ocultos e widget. Ficam em %LOCALAPPDATA%\Optimize4\preferences.txt.

Ações administrativas abrem este mesmo executável uma vez, com uma lista fixa de tarefas, e o auxiliar encerra ao terminar. Não há serviço nem elevação permanente. Os exemplos de filtro, como dias: e ordem:escrita, são iguais nos dois idiomas.
