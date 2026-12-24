# Manutenção • Alpha 50

| Frente | Disponível | Pendente antes da candidata |
|---|---|---|
| Integridade, SFC e DISM | Confirmação e integração prévias existentes | Validar códigos e elevação em VM descartável. Nenhuma execução nesta rodada. |
| Componentes Windows | Prévia textual de AnalyzeComponentStore | Interpretação da saída e cenários indisponíveis |
| Windows Update | Serviços, sinais de reinício e eventos | Investigar causas sem redefinir serviços |
| Volumes | Política TRIM, indicador VolumeDirty e exemplos textuais de análise | Conferir drivers, volumes sem indicador e permissões. Não inferir saúde pela ausência de sinal. |
| Energia | Plano ativo e prévia de listagem | Validar troca e reversão em ambiente isolado |
| Restauração | Listagem de pontos quando autorizada | Validar criação e recuperação em máquina descartável |
| Eventos e reinícios | Eventos críticos e desligamentos inesperados | Correlação temporal sem afirmar causalidade |
| Dumps | Metadados | Análise de conteúdo permanece ausente |

As prévias são explicações fixas. C: é ilustrativo. Nenhum comando de prévia é enviado ao shell.

## Alpha 45

Limpar componentes, Limpeza de Disco, Otimizar unidade C e Limpar cache DNS foram acrescentados com confirmação e elevação sob demanda. Falta executar as quatro em VM descartável.

## Alpha 46

Criar ponto, Restaurar sistema e Proteção do sistema foram acrescentados. A troca de plano de energia fica em Sistema e pede confirmação. A limpeza do cache do Windows Update pausa e retoma os serviços pelo auxiliar administrativo. A da Otimização de Entrega usa o comando próprio do Windows. Nada disso foi executado de verdade. Falta a VM descartável.

## Alpha 47

Os estados e tipos de início dos serviços do Windows Update aparecem em português. Nenhuma ação de manutenção mudou.

## Alpha 48

Nenhuma ação de manutenção mudou.

## Alpha 49

A limpeza do sistema usa o mesmo canal corrigido nesta versão. Ela ainda não foi executada com administrador.

## Alpha 50

A lista completa de pontos de restauração exige administrador. Sem ele, Manutenção mostra a última criação registrada pelo Windows, que pode já ter sido removida. O estado da proteção vem do valor RPSessionInterval e só gera aviso, sem impedir a tentativa.
