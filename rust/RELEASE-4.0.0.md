# Optimize 4.0.0 para Windows x64

A versão portátil reúne 24 módulos em uma interface nativa com temas claro e escuro, destaque verde, busca por módulo e atalhos de teclado. O painel de desempenho mantém até 60 amostras. Os relatórios podem ser ampliados e exportados em CSV ou JSON.

## Como começar

1. Baixe o ZIP Optimize-4.0.0-windows-x64-simples.zip e extraia em uma pasta nova. O executável não tem assinatura digital. Confira o SHA-256 antes de executar.
2. Abra Optimize.exe como usuário comum. A janela deve indicar 4.0.0. As preferências locais da linha 4.0 são compartilhadas.
3. Na tela inicial, escolha Liberar espaço para analisar o computador, Explorar uma pasta para ver o que ocupa espaço ou Ver minha conexão para consultar a rede. Esses atalhos não apagam arquivos.
4. Use Todas as ferramentas para expandir o menu ou Ctrl+K para buscar por expressões como “disco cheio”. Ctrl+T troca o tema. Ative Ao vivo para acompanhar as leituras. Ver detalhes abre os filtros e a exportação.
5. Na Limpeza, siga as três etapas para selecionar, revisar e confirmar. Mantenha Bloquear alterações ativado durante a exploração. Desbloqueie apenas a operação que deseja confirmar.

## Cuidados

A limpeza é definitiva. Revise os grupos, salve seu trabalho e feche os aplicativos antes de continuar. Ao reabrir o navegador, algumas abas podem não voltar. A prévia vale dez minutos. O bloqueio volta antes da confirmação, com Não como opção padrão. A quarentena não libera espaço e a migração de caches só simula a operação.

## Validação e limites conhecidos

- Windows 10 x64. A verificação de layout abrangeu 74 estados simulados, cinco tamanhos de janela, dois idiomas e dois temas. O ensaio de limpeza usou apenas arquivos fictícios.
- A suíte padrão registrou 256 aprovações, 17 testes ignorados e duas falhas que também ocorreram na base anterior. A gravação em uma chave descartável do Registro foi negada e o Windows Restart Manager não identificou o processo com arquivo aberto. Cinco testes adicionais de consultas locais passaram. A consulta direta ao Restart Manager falhou com o erro 29 do Windows.
- Não houve validação em Windows 11, em monitores com escalas diferentes, com Narrador, alto contraste ou redução de movimento do sistema. Operações administrativas reais não foram executadas no ensaio desta versão.
