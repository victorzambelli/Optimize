# Optimize 4.0.0 para Windows x64

A versão portátil reúne 24 módulos em uma interface nativa com temas claro e escuro, destaque verde, busca por módulo e atalhos de teclado. O painel de desempenho mantém até 60 amostras. Os relatórios podem ser ampliados e exportados em CSV ou JSON.

## Como começar

1. Baixe o ZIP Optimize-4.0.0-windows-x64.zip e extraia em uma pasta nova. O executável não tem assinatura digital. Confira o SHA-256 antes de executar.
2. Abra Optimize.exe como usuário comum. A janela deve indicar 4.0.0. As preferências locais da linha 4.0 são compartilhadas.
3. Na tela inicial, escolha Liberar espaço para analisar o computador, Explorar uma pasta para ver o que ocupa espaço ou Ver minha conexão para consultar a rede. Esses atalhos não apagam arquivos.
4. Use Todas as ferramentas para expandir o menu ou Ctrl+K para buscar por expressões como “disco cheio”. Ctrl+T troca o tema. Ative Ao vivo para acompanhar as leituras. Ver detalhes abre os filtros e a exportação.
5. Na Limpeza, siga as três etapas para selecionar, revisar e confirmar. Mantenha Bloquear alterações ativado durante a exploração. Desbloqueie apenas a operação que deseja confirmar.

## Cuidados

A limpeza é definitiva. Revise os grupos, salve seu trabalho e feche os aplicativos antes de continuar. Ao reabrir o navegador, algumas abas podem não voltar. A prévia vale dez minutos. O bloqueio volta antes da confirmação, com Não como opção padrão. A quarentena não libera espaço e a migração de caches só simula a operação.

## Validação e limites conhecidos

- Windows 10 x64. A suíte padrão passou em 258 testes, com 17 ignorados e nenhuma falha. A consulta direta ao Restart Manager passou separadamente.
- Em desktop isolado, 1.480 verificações de geometria (74 estados, cinco tamanhos, dois idiomas e dois temas). Contagem GDI de 38 antes e depois dos ciclos. A limpeza removeu apenas os 41 itens fictícios selecionados. A confirmação de DISM foi recusada.
- No executável de distribuição, Esc limpou a busca. Mediana de memória residente de 10,68 MiB em três aberturas nesta máquina. O consumo varia com o uso.
- Faltam testes com Windows 11, escalas de tela diferentes, Narrador, alto contraste, movimento reduzido e navegação completa por teclado. Não foram executadas operações administrativas reais.
