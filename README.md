# LocalControl — Controle Remoto & Espelhamento LAN (estilo LocalSend)

Aplicação desktop em **Rust (Tauri v2)** + **TypeScript & React** para controlar outro computador ou espelhar a sua tela na rede local (ou via IP direto / VPN).

## Download (Windows)

Escolha uma das opções abaixo para rodar nos dois computadores — **nenhuma DLL externa é necessária**:

- **[Instalador Windows (`LocalControl-Setup.exe`)](https://github.com/IcaroGundim/localcontrol/releases/latest/download/LocalControl-Setup.exe)** — *Recomendado: cria atalhos e instala automaticamente o WebView2 Runtime caso o Windows ainda não possua.*
- **[Executável Portátil (`localcontrol.exe`)](https://github.com/IcaroGundim/localcontrol/releases/latest/download/localcontrol.exe)** — *Arquivo único independente (`WebView2LoaderStatic` embutido).*
- Todas as versões: [GitHub Releases](https://github.com/IcaroGundim/localcontrol/releases)

> Na primeira execução, se o Firewall do Windows solicitar permissão, libere em **Redes Privadas** (`55318/UDP` para descoberta LAN e `55319/TCP` para transmissão).

## Modos dentro do mesmo aplicativo

1. **Controlar / Espelhar**:
   - **Controlar**: assume o controle de outro computador descoberto na rede local (mouse, teclado, troca de monitor, clipboard).
   - **Espelhar minha tela**: transmite a tela do **seu** computador para o computador de destino em modo **somente visualização** — **você continua no controle total** do seu computador.
2. **Receber Conexão**:
   - Exibe seu nome na rede, IPs locais e permite escolher entre **Aprovação Manual** ou **Acesso Automático com PIN de 6 dígitos**.
   - Aceita tanto sessões de controle remoto quanto sessões de espelhamento de tela recebidas.
3. **Atualização em 1 clique**:
   - Em **Configurações → Atualizações do aplicativo**, clique em **Verificar atualizações**.
   - Quando houver uma nova release publicada no GitHub (`localcontrol.exe`), clique em **Atualizar agora** para baixar, substituir o executável em execução e reiniciar automaticamente.

## Como publicar novas atualizações para todos os usuários

1. Atualize a versão em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json` (ex.: `0.2.0`).
2. Faça commit e crie uma tag:
   ```bash
   git tag v0.2.0
   git push origin main --tags
   ```
3. O workflow [.github/workflows/release.yml](.github/workflows/release.yml) compila o `localcontrol.exe` (estático, sem dependências externas) e o instalador `LocalControl-Setup.exe` automaticamente na GitHub Release.

## Desenvolvimento e Testes

```bash
npm install
npm run build
cd src-tauri && cargo test
npx tauri dev
```

Para gerar o executável local (`src-tauri/target/release/localcontrol.exe`):

```bash
npx tauri build --no-bundle
```
