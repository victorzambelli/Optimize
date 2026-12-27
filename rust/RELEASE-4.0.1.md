# Optimize 4.0.1 para Windows x64

## Aviso de segurança

Foi relatada uma detecção comportamental do Microsoft Defender (Behavior:Win32/DefenseEvasion.A!ml) durante o uso da versão 4.0.0. A causa continua em investigação. Não foi possível verificar a identidade do arquivo em quarentena nem reproduzir o alerta no computador afetado. A 4.0.1 não tem assinatura digital e não há confirmação de que o alerta esteja resolvido.

Mantenha as proteções do Windows ativas. Se o Defender emitir um alerta, interrompa o uso, mantenha o arquivo em quarentena e não adicione exceções. Para relatar o problema, informe a versão e a ação executada, sem expor dados pessoais.

## O que mudou

- Ícone integrado ao executável em dez tamanhos e controles de janela no próprio cabeçalho.
- Indicadores circulares para a primeira leitura de CPU e RAM. O modo Ao vivo mantém o histórico.
- Atalhos lado a lado quando há espaço e em lista nas janelas menores.
- Proteção adicional na limpeza administrativa de arquivos. Se a lista de arquivos ou os dados de identificação divergirem da prévia, o Optimize ignora o grupo e pede uma nova análise. A comparação usa caminhos e metadados, sem ler o conteúdo dos arquivos. Esta correção é independente do alerta acima.

## Uso

Extraia o ZIP em uma pasta nova. O programa é portátil e compartilha preferências com a linha 4.0. Use uma conta comum. Ctrl+K abre a busca e Ctrl+T alterna o tema. Para explorar as ferramentas, mantenha Bloquear alterações ativado. A limpeza definitiva não pode ser desfeita. A quarentena do Optimize é um recurso separado da quarentena do antivírus.
