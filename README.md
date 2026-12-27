# Optimize 4.0.1

Aplicativo portátil de diagnóstico, monitoramento e limpeza para Windows x64, escrito em Rust.

## Download

**Aviso de segurança.** Uma detecção comportamental do Microsoft Defender relatada na 4.0.0 segue em investigação. Ainda não há confirmação de resolução na 4.0.1. Mantenha o antivírus ativo e respeite a quarentena.

Consulte as [notas da versão](rust/RELEASE-4.0.1.md) e a [página da 4.0.1](https://github.com/victorzambelli/Optimize/releases/tag/v4.0.1). O ZIP portátil contém o executável sem assinatura digital, LEIA-ME.txt e SHA256SUMS.txt.

## Primeiros passos

- **Visão geral** mostra CPU, memória e armazenamento. Escolha **Liberar espaço**, **Explorar uma pasta** ou **Ver minha conexão**. Ative **Ao vivo** para acompanhar até 60 amostras.
- **Todas as ferramentas** expande o menu de oito atalhos para até 24 módulos. **Ctrl+K** também encontra ferramentas ocultas. Experimente “disco cheio”, “internet lenta” ou “arquivos repetidos”. **Ctrl+T** alterna entre claro e escuro.
- **Ver detalhes** abre o relatório da Visão geral com filtros e exportação. **Ampliar relatório** dá mais espaço ao texto das outras telas. CSV e JSON exportam as linhas visíveis do relatório.
- **Limpeza** começa pela análise. Marque os grupos que deseja limpar e confira a seleção antes de desbloquear. A prévia expira em dez minutos.
- **Preferências** permite trocar entre português e inglês, aumentar o texto e escolher os módulos visíveis.

A remoção de arquivos é definitiva. Antes de fechar aplicativos, salve o trabalho aberto. As abas do navegador podem não voltar. A quarentena move os itens e não libera espaço. A migração de caches permanece disponível apenas para simulação.

## Compilação da versão 4.0

Com a ferramenta Rust para Windows x64, entre em [rust](rust/) e execute `cargo build --release --locked`. Consulte o [guia da interface](rust/README.md) e as [notas da versão](rust/RELEASE-4.0.1.md).

---

## Versão anterior em C# (3.1)

O código da interface anterior permanece em `Source/`. A [versão 3.1](https://github.com/victorzambelli/Optimize/releases/tag/v3.1.0) continua disponível para download. As instruções a seguir dizem respeito apenas à 3.1.

### O que faz
**★ Limpeza Completa** (pede administrador só quando você inicia):
- Temporários (%TEMP% e Windows\Temp)
- Cache dos navegadores: Chrome, Edge, Brave, Opera e Opera GX (cookies, logins e abas ficam)
- Cache de apps: Spotify, Discord, Steam, Epic, VS Code, Cursor, Obsidian, Streamlabs e Teams
- Cache do Windows Update e do Delivery Optimization
- Relatórios de erro e dumps
- Limpeza de Disco do Windows automática (sem mexer em Downloads nem no Windows.old)
- Lixeira, Flush DNS e otimização do disco (TRIM no SSD / defrag no HD)
- Opcionais: shaders, DISM e Prefetch

**Manutenção Windows:** DISM e SFC (verificar/reparar), componentes antigos, otimizar unidades e mais.

**Storage Explorer:** mostra o que está ocupando espaço no disco (somente leitura).

**Analisar limpeza:** modo cuidadoso, com prévia arquivo por arquivo.

### Segurança
- Só apaga dentro de pastas de cache, temp e log conhecidas. Nunca na raiz do disco, no Windows, no seu perfil ou em Program Files.
- Nunca segue atalhos de pasta (junctions). Arquivos em uso são pulados.
- Antes de começar, ele mostra o que vai fazer e quais apps vai fechar.

### Compilar
Requer o .NET 10 SDK.
```
dotnet publish -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -o publish
```
