# Optimize — By King

Ferramenta de limpeza e otimização para Windows 10/11. É a versão com interface do antigo `optimize.bat`.

## Download
Baixe o `Optimize.exe` em **[Releases](../../releases/latest)** e abra. Não precisa instalar nada.

> O Windows pode mostrar o aviso "O Windows protegeu o computador" (SmartScreen), porque o exe não é assinado. Clique em **Mais informações → Executar assim mesmo**.

## O que faz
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

## Segurança
- Só apaga dentro de pastas de cache, temp e log conhecidas. Nunca na raiz do disco, no Windows, no seu perfil ou em Program Files.
- Nunca segue atalhos de pasta (junctions). Arquivos em uso são pulados.
- Antes de começar, ele mostra o que vai fazer e quais apps vai fechar.

## Compilar
Requer o .NET 10 SDK.
```
dotnet publish -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -o publish
```
