# Project Stage

Aplicativo desktop (Windows / Tauri v2 + Rust + React) para pedidos de música em lives na Twitch tocados pelo **Apple Music**, construído como fork em **GPL-3.0** do [AppleCrap](https://github.com/kerdylives-beep/applecrap) de **KerdyLives**.

## O que vem do AppleCrap (preservado integralmente)
- Player embarcado WebView2 do `music.apple.com` via `PlayerBridge` + MusicKit (sem depender de apps externos do iTunes/Apple).
- Comandos literais do chat: `!sr`, `!remove`, `!song`, `!queue`, `!listen`, `!skip` (apenas mods e streamer).
- Login da Twitch via Device Code Flow (com Client ID público embutido `iusqdinm6qcqk11tpyulcnvy6xu4o9` e campo opcional para substituição em Ajustes).
- Pontos do Canal via Twitch EventSub WebSocket (entrando na fila como prioridade Normal).
- Modo Ouvir Juntos, atalhos de mídia, seleção de dispositivo de saída de áudio e cofre DPAPI no Windows.

## Recursos adicionados no Project Stage
- Interface e respostas no chat 100% em **português do Brasil**, com identidade visual cristal (vidro azul-noite `#121628 → #0b0f1d`, borda furta-cor, destaques aqua `#8ff0ff`, fonte Montserrat embutida).
- Fila com prioridade (`PixGG > Bits > Sub/VIP > Normal`) e limites configuráveis por pessoa (`Normal: 3`, `Sub/VIP: 6`, `Pago: +1 extra`, `Mod/Streamer: ilimitado`).
- Lista **`Pedidos pagos`** para aprovação manual (`Adicionar` / `Dispensar`) de doações via **PixGG** (widget privado salvo no cofre DPAPI) e **Bits** (mínimos padrão `R$ 5,00` e `100 bits`, exigindo `!sr` na mensagem; valores abaixo do mínimo são ignorados silenciosamente).
- Bloqueio de músicas, artistas e faixas explícitas (`Bloquear faixas explícitas` desligado por padrão; preferência automática pela versão explícita quando existir clean + explícita; alerta claro + encaminhamento para **Precisa de atenção** se a conta Apple Music recusar a reprodução por restrição de conteúdo).
- Resolução de links de **Apple Music**, **Spotify**, **YouTube** e **YouTube Music** com seleção determinística de estúdio/explícita.
- Salvamento automático dos pedidos aceitos em playlist fixa do Apple Music (`Pedidos da Live`, configurável).
- Histórico pesquisável, Ranking de viewers e Retrospectiva Mensal e Anual (origens: Chat, Pontos do canal, PixGG, Bits) com exportação de **Card PNG**.
- Overlay transparente **560×240** para OBS, **Painel Dock do OBS** e endpoints locais para **Stream Deck** (`/control/*`), todos protegidos em `127.0.0.1` com token criptográfico e proteção contra DNS rebinding.

## Licença e Créditos
Distribuído sob a **GNU General Public License v3.0 (GPL-3.0)** — veja [`LICENSE`](LICENSE) e [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
Créditos integrais ao projeto original **AppleCrap** por KerdyLives: https://github.com/kerdylives-beep/applecrap
