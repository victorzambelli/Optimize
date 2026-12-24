# Alpha 35 local • Ensaio nativo recomendado

Não inicie uma segunda execução se já houver coleta em andamento. Em PowerShell, na pasta extraída, confira o hash com SHA256SUMS.txt. Este modo não depende de execução de scripts, elevação ou serviços.

Rodada curta nativa (três leituras, cinco segundos de intervalo):

    Start-Process -WindowStyle Hidden -Wait -PassThru -FilePath .\Optimize-4-alpha35.exe -ArgumentList '--monitor-check'

Para 24 horas em sessão estável, use somente quando disponível:

    Start-Process -WindowStyle Hidden -Wait -PassThru -FilePath .\Optimize-4-alpha35.exe -ArgumentList '--monitor-24h'

Mantenha a sessão e energia normais. Saída 0 significa coleta sem irregularidades detectadas. Saída 2 exige revisão. Não há reinício automático. Veja os CSV em %TEMP%\OptimizeFixture-*.csv. O nome da pasta de dados corresponde ao CSV sem extensão. Não remova durante a coleta. Um processo acompanha 97 amostras, separadas por 900 s. Cada amostra acrescenta um arquivo de um byte e exige crescimento de um byte após a primeira. A pasta contém apenas a última resposta e histórico horário limitado. Falha encerra a rodada. Não é o agendador da interface.

No CSV nativo unix_ms é UTC em milissegundos desde 1970, delta_ms é o intervalo. Confira 97 amostras válidas, duração de pelo menos 86400000 ms e nenhuma anomalia. gap acima de 1350 s, early abaixo de 450 s, clock-back se delta não positivo. active e newAlerts usam 0 para nenhum, 1 para pouco espaço, 2 para queda e 3 para ambos. Só a entrada na condição gera novo alerta. Não dispara balões. Um intervalo não identifica a causa da pausa.

## Alternativa com processo independente por amostra

Somente se a política local já permitir scripts. Não altere a política. Os campos e limites abaixo são específicos do script.

# Storage Monitor em Windows

O ensaio mede continuidade do histórico de uma pasta descartável entre processos independentes. O relógio e o espaço livre do volume são reais. O ensaio não aciona a interface, o agendador interno, notificações, limpeza ou mudanças de energia.

## Execução

Extraia o ZIP em uma pasta local de teste. Abra PowerShell nessa pasta como usuário comum. Troque o nome do executável abaixo pelo que veio no pacote.

```powershell
.\longrun.ps1 -Exe '.\Optimize-4-alpha35.exe' -Short
```

Verifique o SHA-256 impresso contra o manifesto da versão. A rodada curta coleta três amostras com cinco segundos entre inícios. Para o ensaio prolongado, mantenha a sessão aberta e rode em separado:

```powershell
.\longrun.ps1 -Exe '.\Optimize-4-alpha35.exe'
```

São 97 amostras com intervalos de 900 segundos, cerca de 24 horas se não houver interrupção. O script aguarda entre coletas, sem recuperar intervalos perdidos por meio de rajadas. Não provoca suspensão. Use Ctrl+C para parar. Cada execução cria uma pasta nova em TEMP e um CSV ao lado. Guarde o caminho mostrado. Repetir o script começa outro ensaio.

## Critérios

- Confira 97 linhas, amplitude entre primeira e última data UTC de ao menos 24 h, state igual a ok e timing igual a start na primeira linha e ok nas demais. O teste curto não substitui este critério.
- O intervalo é registrado em segundos. gap indica mais de 1,5 vez o período esperado. early indica menos de metade e clock-back marca avanço nulo ou negativo. Uma lacuna não prova suspensão. Verifique relógio, eventos e horário observado. Se ocorrer suspensão natural, confirme amostras posteriores válidas e histórico íntegro. Marque o ensaio como descontínuo.
- state igual a failed invalida a amostra. Um erro mantém o último estado conhecido de alerta e não confirma recuperação. Timeout de 30 s interrompe o ensaio sem encerrar processos à força. O programa precisa retornar 0 e atualizar result.txt, lido até 64 KiB. Mudança de hash interrompe o teste.
- active registra low para pouco espaço e drop para queda acumulada. newAlerts só registra a entrada em cada condição após ausência confirmada. Uma condição persistente não deve repetir a entrada. A deduplicação aqui vale para o CSV da execução, sem validar balões reais. Se nenhuma condição ocorreu, registre a cobertura de alertas como pendente nesse ensaio. Não ocupe o disco para provocar alertas.
- O CSV tem até 97 linhas de dados, sem cópias do relatório. Confira a pasta history e o último result.txt antes de descartar os dados. A série do aplicativo é horária e retém até 30 pontos, portanto não corresponde linha a linha ao CSV. Não compartilhe caminhos pessoais. A pasta de teste e o CSV são preservados para revisão.

Teste complementar na interface: use apenas a pasta input descartável, com Monitorar ativado na tela de snapshots. Registre separadamente os horários de coletas visíveis, minimização e reabertura. A rodada por linha de comando não demonstra comportamento da bandeja ou retomada de um processo que permaneceu aberto.

No modo curto cada reabertura acrescenta um arquivo de um byte e verifica o crescimento frente à coleta anterior. O aplicativo limita a previsão à série posterior à última lacuna maior que três horas.

## Validação nativa da Alpha 28

A coleta valida automaticamente o CSV ao terminar. Para revisar um CSV nativo local, use no PowerShell a partir da pasta do executável, ajustando o caminho absoluto sem alterar o arquivo original.

    $csv = 'C:\pasta\amostras.csv'
    $p = Start-Process -WindowStyle Hidden -Wait -PassThru -FilePath .\Optimize-4-alpha35.exe -ArgumentList '--validate-short', ('"' + $csv + '"')
    $p.ExitCode

Use --validate-24h para 97 pontos. Código 0 indica série consistente. Código 2 indica arquivo inacessível, inválido ou incompleto. Limite de 64 KiB, apenas CSV nativo. Validação de consistência não autentica a origem. Logs do script PowerShell usam outro formato.

## Acompanhamento somente leitura

Ao iniciar a coleta, anote o PID, StartTime.ToString('o'), caminho absoluto do executável e CSV novo em TEMP. Se já existir uma rodada, preserve-a. Quando a política local permitir scripts, consulte o progresso sem relançar o coletor.

    .\monitor-status.ps1 -Csv $csv -CollectorId $collectorId -Started $started -Exe $exe

O script compara o PID, caminho e início exato com o processo atual. O primeiro ponto precisa estar a até 10 segundos do início informado. A consulta não autentica o log. Um processo sem confirmação exige investigação antes de qualquer nova coleta. O estado overdue indica atraso acima de 22 min 30 s. O estado review indica anomalias. Em await-native-validation confirme a procedência, aguarde o término e use --validate-24h no CSV original com o executável da coleta. Uma série consistente não prova suspensão ou entrega de notificações.

## Ensaio separado da interface

No repositório de desenvolvimento, execute timer-test.ps1 -DistributionExe com o caminho absoluto do portátil. O teste usa perfil local descartável, uma cópia de dados sintéticos, temporizador de 15 minutos e janela minimizada. Não restaure a janela durante a prova. Sem argumento, o script usa o binário debug com intervalo acelerado. Registro do ícone, posição, aceite da notificação, evento de exibição pelo Windows e confirmação visual são evidências distintas.
