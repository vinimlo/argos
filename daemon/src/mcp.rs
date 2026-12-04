//! `argosd mcp`: an MCP server over stdio (JSON-RPC 2.0, one message per line) with the tools a
//! session uses on the sessions of its own profile: list, read, open, end. A client of the socket
//! like every other subcommand, so it works right after `make install-daemon`, with no restart.
//! Its `instructions` reach the system prompt of every session that loads it (his ask, 05/11).

use std::io::{self, BufRead, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use argos_core::caller::{caller, pick_in, scope};
use argos_core::company;
use argos_core::context;
use argos_core::list;
use argos_core::morning;
use argos_core::pending::{self, Item, Kind};
use argos_core::profile::{PendingSource, ProfileTable};
use argos_core::proto::{SessionView, TalkCall};
use argos_core::queue;
use argos_core::round;
use serde_json::{Value, json};

use crate::cli::{self, Fail};
use crate::{mirror, peek};

/// What every session that loads the server reads in its system prompt.
pub const INSTRUCTIONS: &str = "\
As sessões do Claude Code dele vivem no Argos, o app de Mac: cada uma tem nome, pasta, estado e conversa. \
Estas ferramentas veem e mexem só nas sessões do seu perfil. Use-as no lugar do ~/.argos/bin/argosd pelo Bash, \
e nunca pkill para fechar uma sessão: o texto de um pedido fica na linha de comando de outras sessões.
- argos_list: as sessões abertas do trilho, com nome, estado (trabalhando, esperando você, parada, em segundo \
plano, dormindo), pasta, a última entrada dele e o id da conversa, e uma linha com quantas fecharam hoje; \
todas=true traz as fechadas também.
- argos_read(session): o que a sessão está fazendo, para decidir sem abrir a janela: o estado, a última linha \
de Estado, as últimas respostas que o Argos guardou (ou, sem elas, o pedido dele e a resposta, do espelho do \
duck-os) e o fim da tela, onde aparecem \
a pergunta ou a permissão que ela espera.
- argos_open(name, folder, prompt): abre uma sessão nova numa pasta do seu perfil, com o pedido inicial no \
argumento. O nome segue ^[a-z0-9-]{1,40}$, e free_name=true põe um número se ele já estiver em uso. Para \
retomar uma conversa, passe resume com o id dela no lugar do prompt; se ela estiver aberta fora do Argos (no \
fundo do Claude Code ou em outro terminal), a linha só espera ela fechar, e a resposta diz isso. Quando a \
sessão aberta com um pedido termina (a linha de Estado diz feito, ou segue: nada, plano acabou sem esperar por \
ele), o Argos manda um recado a você (ou à central do perfil, se você já não estiver no trilho), uma vez por \
fim: leia-a com argos_read, feche-a ou dê a próxima etapa.
- argos_end(session): encerra como o Encerrar da janela, tira a sessão do trilho, fecha junto o terminal dela \
na coluna e devolve a linha para retomar a conversa. Nunca encerra a central. Sessão trabalhando, esperando, \
abrindo, com comando em segundo plano, numa conversa no fundo do Claude Code (que segue rodando depois) ou com o \
terminal rodando um comando só fecha com force=true, e force só quando ele pediu.
- argos_wake(session): acorda uma sessão dormindo do seu perfil. Uma sessão parada há 3 h, que não espera por \
ele, dorme: o argos_list e o argos_read dizem dormindo, e o Claude Code dela não está aberto, então um \
SendMessage não a acha. O argos_wake a põe na fila das ondas, e ela volta com a mesma conversa.
- argos_unqueue(session): tira da fila das ondas uma sessão do seu perfil que espera nela para abrir (um \
\"Retomar todas\", um reinício, um argos_wake, um recado). Ela fica no trilho, fechada e sem dormir, com a \
conversa, as páginas e os recados guardados, que chegam quando ele a retomar. Para tirar só da fila, nunca o \
argos_end, que a tira do trilho.
- argos_send(session, text): um recado para uma sessão dormindo do seu perfil. O Argos o guarda, acorda a sessão \
e o digita quando ela estiver parada, com o seu nome: os recados chegam na ordem em que vieram, cada um uma vez. \
Para uma sessão acordada, use SendMessage.
- argos_remind(at, text, session): um lembrete com hora, para esta sessão ou outra do seu perfil. at é \
dd/mm hh:mm ou só hh:mm (as próximas 24 h), no relógio dele, até 30 dias à frente. Na hora, o Argos o digita na \
sessão parada, acorda a que dorme ou, se ela estiver fechada ou fora do trilho, abre uma sessão nova na pasta dela \
com o lembrete como pedido. Nunca para uma pasta de outro cliente.
- argos_pending(session): os pedidos dele que seguem abertos nas Pendências do Argos daquela sessão (os Para você \
e Decisão sua que a janela viu), com o id de cada um.
- argos_pending_check(id, note): quando você mesmo viu que um pedido foi feito, deixa uma frase dizendo o que viu. \
Uma nota que cita o arquivo ou a hora do que você viu, sem falha escrita, tira um Para você da lista dele para \
\"Saiu porque foi feito\", que ele pode desfazer, e uma que cita um PR ou um commit também, quando o gh dele \
confirma o PR mesclado ou o commit na branch principal; um PR citado que o gh acha sem merge o deixa na lista. Uma \
Decisão sua sai só com a resposta dele na nota. Fora isso, o pedido fica na lista com a nota, e só ele o tira.
- argos_company: o mapa da empresa do seu perfil: cada setor, ligado ou desligado, com os postos, o ocupante ou \
\"a contratar\" e as tarefas de cada um, os serviços e a bancada, com quem espera por ele, quem travou e quem está feito.
- argos_company_assign(session, post): pendura uma sessão do seu perfil num posto da empresa; sem post, solta \
para a bancada. Não abre nem fecha nada. Só a central, em qualquer posto, e o chefe de um setor, com a bancada e \
as tarefas do setor dele e só nos postos do setor dele.
- argos_company_power(sector, on, reason): liga ou desliga um setor da empresa do seu perfil, como o botão do mapa. \
Só a central. Pede o ok dele na janela do Argos: a chamada espera até ele responder, até 2 minutos, e diz o que \
houve. reason é o motivo, nas suas palavras, que ele lê marcado como seu. Depois de uma recusa, do prazo ou da \
janela fechada, não peça de novo no mesmo turno: leve a ele como Decisão sua.
- argos_company_hire(post, reason): contrata um posto \"a contratar\" de um setor da empresa do seu perfil: a \
sessão com o nome do posto abre na pasta do setor, com o modelo e o esforço do cargo. Com o ocupante fechado (o \
Encerrar da janela ou um reinício), reabre a mesma linha com a mesma conversa, ou com uma nova se ela nunca chegou \
a ser gravada; o argos_end tira a linha do trilho e deixa o posto a contratar. Só a central; o chefe de um \
setor abre pelo Ligar, e um serviço, pela janela. Pede o ok dele na janela do Argos, como o argos_company_power, \
com as mesmas regras. O argos_open não abre uma sessão com o nome de um posto.
- argos_front_board(sector, fronts): escreve o quadro das frentes de um setor, que o Panorama dele mostra: \
uma frente por trabalho aberto, com sessão viva ou sem, cada uma com onde está, o que andou hoje, o próximo passo, \
o que é dele (com o id do pedido) e os números copiados da fonte com a hora da leitura. Troca o quadro inteiro do \
setor. Só a central, em qualquer setor, e o chefe do setor, no dele.
- argos_round: a ronda da central, as sessões abertas do seu perfil agrupadas pela última linha de Estado \
(esperando ele, na mão da central com o passo pronto, presas, andando, sem linha, feitas), com os pedidos dele \
embaixo de quem pediu e, no topo, \"Chamando agora\". Na central, \"· mudou\" marca o que mudou desde a \
leitura anterior dela. Ao pedido \"panorama\", responda com as duas linhas do topo.
- argos_talk_open(para, tipo, assunto, texto), argos_talk_reply(conversa, texto) e argos_talks: as conversas \
com outro perfil pelo Argos, só com um perfil que o seu declara. De pasta de cliente, só a central do perfil, \
com a lista privada do perfil (~/.argos/privado/<perfil>.txt) escrita por ela. A mensagem de uma \
sessão passa pela central do perfil antes de sair, e a resposta chega digitada na sessão. A central confere a \
saída com argos_talk_review(mensagem, acao, motivo) e decide a entrada com argos_talk_decide(conversa, acao, \
sessao, motivo); quem fala por um lado encerra com argos_talk_decide, acao encerrar. Uma conversa aberta no \
duck-os segue lá, com a ferramenta que a mensagem dela nomeia.
- argos_queue: a fila de trabalhos do Argos: cada classe (sessao, fundo), as vagas, quem segura cada uma e há \
quanto tempo, quem espera e há quanto tempo, e os atrasados (mais de 30 min na fila) com o motivo. Só lê. Para \
um trabalho pesado do Mac (fora o seu turno) esperar a vez: `~/.argos/bin/argosd vaga fundo --chave <chave> -- \
<comando>`.";

const PROTOCOL: &str = "2025-06-18";
const MIRROR_WITHIN: Duration = Duration::from_secs(5);

/// How long `argos_open` waits for the new session's conversation id (`ARGOS_MCP_ID_WAIT_MS`).
fn id_wait() -> Duration {
    std::env::var("ARGOS_MCP_ID_WAIT_MS")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map_or(Duration::from_secs(8), Duration::from_millis)
}

/// Where the call comes from: what `scope` needs, read once at start.
struct Caller {
    home: PathBuf,
    user_home: PathBuf,
    key: Option<String>,
    ancestors: Vec<u32>,
    cwd: String,
    /// Where the duck-os mirror is asked, or none (`ARGOS_DUCKOS_ADDR=off`).
    duckos: Option<String>,
    /// What Claude Code gave up on while a call waits.
    abandoned: Abandoned,
}

/// The calls Claude Code cancelled (`notifications/cancelled`, by `requestId`), and whether it went
/// away (standard input closed): a call that waits for his ok stops waiting, so argosd takes the
/// dialog off his screen before a click of his could land on an ask no one listens to.
#[derive(Clone, Default)]
struct Abandoned {
    cancelled: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    gone: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Abandoned {
    /// Whether a call waiting for his ok stops waiting: Claude Code cancelled it, or went away.
    fn of(&self, id: &Value) -> bool {
        self.gone.load(std::sync::atomic::Ordering::Acquire) || self.cancelled(id)
    }

    /// Whether Claude Code cancelled the call `id`: it gets no answer.
    fn cancelled(&self, id: &Value) -> bool {
        self.cancelled
            .lock()
            .is_ok_and(|ids| ids.contains(&id.to_string()))
    }
}

/// The request a `notifications/cancelled` line cancels, as its JSON text.
fn cancelled_id(line: &str) -> Option<String> {
    let msg: Value = serde_json::from_str(line).ok()?;
    if msg.get("method").and_then(Value::as_str) != Some("notifications/cancelled") {
        return None;
    }
    Some(msg.get("params")?.get("requestId")?.to_string())
}

impl Caller {
    /// The profile table text: the Argos's own, else the perfis one (`profiles::read`).
    fn table_text(&self) -> Option<String> {
        crate::profiles::read(&self.home, &self.user_home, crate::server::now()).table
    }

    fn table(&self) -> ProfileTable {
        self.table_text()
            .and_then(|text| ProfileTable::parse(&text))
            .unwrap_or_default()
    }

    /// The profile of a folder a session would open in. The table reads paths as text, so `.` and
    /// `..` are refused, and a link that leads out of the profile is caught by reading the
    /// resolved folder against the resolved roots: both must say the same profile.
    fn folder_profile(&self, folder: &str) -> Result<String, String> {
        let path = Path::new(folder);
        let plain = path.is_absolute()
            && !path
                .components()
                .any(|c| matches!(c, Component::CurDir | Component::ParentDir));
        if !plain {
            return Err("A pasta tem de ser um caminho absoluto, sem . nem ..".into());
        }
        let real =
            std::fs::canonicalize(path).map_err(|_| format!("A pasta não existe: {folder}"))?;
        let said = self.table().of(folder).to_string();
        let resolved = self
            .resolved_table()
            .of(&real.display().to_string())
            .to_string();
        // The background process files the session under the path as written, so a link either way
        // (out of the profile, or into it from another) would put it in the wrong profile.
        if said == resolved {
            Ok(said)
        } else {
            Err(format!(
                "A pasta {folder} leva, por um link, a {}, que é do perfil {resolved}; abra pela pasta de verdade.",
                real.display()
            ))
        }
    }

    /// The table with every root resolved (links followed), for reading a resolved folder.
    fn resolved_table(&self) -> ProfileTable {
        let text = self.table_text().unwrap_or_default();
        let lines: Vec<String> = text
            .lines()
            .map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
                [id, root] if id != "padrao" => match std::fs::canonicalize(root) {
                    Ok(real) => format!("{id}\t{}", real.display()),
                    Err(_) => line.to_string(),
                },
                _ => line.to_string(),
            })
            .collect();
        ProfileTable::parse(&lines.join("\n")).unwrap_or_default()
    }

    /// The rail and the profile the caller acts in.
    fn rail(&self) -> Result<(Vec<SessionView>, String), Fail> {
        let rail = cli::rail(&self.home)?;
        let me = caller(&rail, self.key.as_deref(), &self.ancestors);
        let profile = scope(me, &self.table(), &self.cwd);
        Ok((rail, profile))
    }
}

/// Serves until standard input closes.
pub fn serve(home: &Path, user_home: &Path) -> ExitCode {
    let me = std::sync::Arc::new(Caller {
        home: home.to_path_buf(),
        user_home: user_home.to_path_buf(),
        key: std::env::var("ARGOS_SESSION")
            .ok()
            .filter(|k| !k.is_empty()),
        ancestors: ancestors(),
        cwd: logical_cwd(),
        duckos: mirror::addr(std::env::var("ARGOS_DUCKOS_ADDR").ok()),
        abandoned: Abandoned::default(),
    });
    // Standard input is read on its own thread, so a cancellation reaches a call that waits.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let abandoned = me.abandoned.clone();
    std::thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        let mut raw = Vec::new();
        loop {
            raw.clear();
            match stdin.read_until(b'\n', &mut raw) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            // A line that is not UTF-8 gets a parse error, never the end of the server.
            let line = String::from_utf8_lossy(&raw).into_owned();
            if let Some(id) = cancelled_id(&line) {
                if let Ok(mut ids) = abandoned.cancelled.lock() {
                    ids.insert(id);
                }
                continue;
            }
            if tx.send(line).is_err() {
                break;
            }
        }
        abandoned
            .gone
            .store(true, std::sync::atomic::Ordering::Release);
    });
    let out = std::sync::Arc::new(std::sync::Mutex::new(io::stdout()));
    // A call that waits for his ok runs on its own thread: the session's other calls go on, and
    // each answer carries its own id. Ended when standard input closes, so its answer still goes.
    let mut waiting = Vec::new();
    for line in rx {
        if line.trim().is_empty() {
            continue;
        }
        if waits_for_him(&line) {
            let (me, out) = (std::sync::Arc::clone(&me), std::sync::Arc::clone(&out));
            waiting.push(std::thread::spawn(move || {
                if let Some(answer) = handle(&me, &line) {
                    say(&out, &answer);
                }
            }));
            continue;
        }
        let Some(answer) = handle(&me, &line) else {
            continue;
        };
        if !say(&out, &answer) {
            break;
        }
    }
    for call in waiting {
        let _ = call.join();
    }
    ExitCode::SUCCESS
}

/// Asks argosd, as the session `by`, for an action that needs his ok, and waits for him: Ok once
/// he said yes. A Claude Code that stops listening before his whole time would leave the dialog on
/// his screen for an ask no one hears: then nothing is asked, or the ask is withdrawn.
fn ask_him(
    me: &Caller,
    id: &Value,
    by: &str,
    ask: argos_core::proto::CompanyAction,
    reason: &str,
) -> Result<(), String> {
    let give_up =
        argos_core::confirm::give_up_after(std::env::var("MCP_TOOL_TIMEOUT").ok().as_deref());
    if !argos_core::confirm::time_enough(give_up, argos_core::confirm::CONFIRM_SECS) {
        return Err(argos_core::confirm::CLAUDE_GIVES_UP.into());
    }
    let asked = cli::company_ask(&me.home, by, ask, reason, &|| me.abandoned.of(id), give_up)
        .map_err(|f| f.text)?;
    if !asked {
        return Err(argos_core::confirm::CLAUDE_GIVES_UP.into());
    }
    Ok(())
}

/// Whether the line is a call that waits: for his ok in the window (up to `CONFIRM_SECS`), or for
/// `gh` (a check that cites a PR or a commit, up to `PROOF_WITHIN_SECS`).
fn waits_for_him(line: &str) -> bool {
    serde_json::from_str::<Value>(line).is_ok_and(|msg| {
        msg.get("method").and_then(Value::as_str) == Some("tools/call")
            && msg
                .get("params")
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .is_some_and(|name| {
                    matches!(
                        name,
                        "argos_company_power" | "argos_company_hire" | "argos_pending_check"
                    )
                })
    })
}

/// Writes one answer line; false once standard output is gone.
fn say(out: &std::sync::Mutex<io::Stdout>, answer: &str) -> bool {
    let Ok(mut out) = out.lock() else {
        return false;
    };
    writeln!(out, "{answer}").and_then(|()| out.flush()).is_ok()
}

/// The folder as the table writes folders: `PWD` when it is this same folder (a shell's path,
/// before any link is resolved), else the resolved one, which on macOS says `/private/var` for
/// `/var`.
fn logical_cwd() -> String {
    let real = std::env::current_dir().ok();
    let pwd = std::env::var("PWD")
        .ok()
        .filter(|p| Path::new(p).is_absolute());
    let same = |a: &Path, b: &Path| {
        std::fs::canonicalize(a)
            .ok()
            .is_some_and(|a| std::fs::canonicalize(b).ok() == Some(a))
    };
    match (pwd, real) {
        (Some(p), Some(r)) if same(Path::new(&p), &r) => p,
        (_, Some(r)) => r.display().to_string(),
        _ => String::new(),
    }
}

/// The processes above this one, its parent first: the session's shell is among them when Claude
/// Code runs inside argos.
fn ancestors() -> Vec<u32> {
    let parent = crate::platform::parent_id();
    if parent <= 1 {
        return Vec::new();
    }
    let mut chain = vec![parent];
    chain.extend(crate::procs::ancestors_of(parent).into_iter().take(15));
    chain
}

/// The answer to one line, or none for a notification.
fn handle(me: &Caller, line: &str) -> Option<String> {
    let Ok(msg) = serde_json::from_str::<Value>(line) else {
        return Some(error(Value::Null, -32700, "Parse error"));
    };
    let id = msg.get("id").cloned()?;
    let method = msg
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => json!({
            "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "argos", "version": env!("CARGO_PKG_VERSION")},
            "instructions": INSTRUCTIONS,
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let (text, is_error) = match call(me, &id, name, &args) {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            // A call Claude Code cancelled gets no answer (MCP: the receiver does not reply).
            if me.abandoned.cancelled(&id) {
                return None;
            }
            json!({"content": [{"type": "text", "text": text}], "isError": is_error})
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string())
}

fn error(id: Value, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

fn tools() -> Value {
    let session =
        json!({"type": "string", "description": "O nome da sessão no trilho, ou a chave dela."});
    json!([
        {
            "name": "argos_list",
            "description": "O trilho do Argos com as sessões abertas do seu perfil, na ordem dele: número, nome, estado (trabalhando, esperando você, parada, em segundo plano, dormindo), perfil, pasta, a última entrada dele e o id da conversa. As fechadas viram uma linha que conta as de hoje. Use antes de ler, abrir ou encerrar uma sessão.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "todas": {"type": "boolean", "description": "O trilho inteiro, as fechadas também (false)."}
                }
            }
        },
        {
            "name": "argos_read",
            "description": "O contexto de uma sessão do seu perfil, para decidir sem abrir a janela: o estado e o motivo de esperar, a última entrada, a última linha de Estado, as últimas respostas que o Argos guardou (ou, sem elas, o pedido dele e a resposta, do espelho do duck-os) e o fim da tela, onde aparecem a pergunta ou a permissão que ela espera. O texto apagado que o Claude Code sugere na caixa (o que o Tab aceita) vem marcado como sugestão, não digitada: ele não escreveu aquilo. Só lê: nada é digitado na sessão.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session,
                    "turns": {"type": "integer", "minimum": 1, "maximum": 10, "description": "Quantos turnos (3)."},
                    "lines": {"type": "integer", "minimum": 1, "maximum": 200, "description": "Quantas linhas do fim da tela (40)."}
                },
                "required": ["session"]
            }
        },
        {
            "name": "argos_open",
            "description": "Abre uma sessão nova do Claude Code no Argos, numa pasta do seu perfil, com o pedido inicial no argumento (nunca na linha de comando). O nome segue ^[a-z0-9-]{1,40}$ e não pode ser central. Para retomar uma conversa, passe resume com o id dela no lugar do prompt. Devolve o nome e a chave. Quando a sessão aberta com um pedido termina (Estado feito, ou segue: nada, plano acabou sem esperar por ele), o Argos manda um recado a você, ou à central do perfil se você já não estiver no trilho.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "O nome no trilho: ^[a-z0-9-]{1,40}$."},
                    "folder": {"type": "string", "description": "A pasta, absoluta ou com ~, de um projeto do seu perfil."},
                    "prompt": {"type": "string", "description": "O pedido inicial, inteiro."},
                    "resume": {"type": "string", "description": "O id da conversa a retomar, no lugar do prompt."},
                    "free_name": {"type": "boolean", "description": "Com o nome em uso, põe um número nele (false)."}
                },
                "required": ["name", "folder"]
            }
        },
        {
            "name": "argos_end",
            "description": "Encerra uma sessão do seu perfil como o Encerrar da janela (/exit em repouso), tira do trilho, fecha junto o terminal dela na coluna e devolve a linha para retomar a conversa. Nunca encerra a central. Sessão trabalhando, esperando, abrindo, com comando em segundo plano, numa conversa no fundo do Claude Code (que segue rodando depois) ou com o terminal rodando um comando só fecha com force=true, e force só quando ele pediu.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session,
                    "force": {"type": "boolean", "description": "Encerra mesmo no meio de um turno ou com o terminal rodando um comando (false). Só quando ele pediu."}
                },
                "required": ["session"]
            }
        },
        {
            "name": "argos_wake",
            "description": "Acorda uma sessão dormindo do seu perfil: ela entra na fila das ondas e volta com a mesma conversa. Uma sessão dorme depois de 3 h parada, sem esperar por ele; o argos_list e o argos_read dizem \"dormindo\".",
            "inputSchema": {
                "type": "object",
                "properties": {"session": session},
                "required": ["session"]
            }
        },
        {
            "name": "argos_unqueue",
            "description": "Tira da fila das ondas uma sessão do seu perfil que espera nela para abrir: ela fica no trilho, fechada e sem dormir, com a conversa, as páginas e os recados guardados, que chegam quando ele a retomar. Para tirar só da fila; o argos_end a tira do trilho.",
            "inputSchema": {
                "type": "object",
                "properties": {"session": session},
                "required": ["session"]
            }
        },
        {
            "name": "argos_send",
            "description": "Um recado para uma sessão dormindo do seu perfil: o Argos o guarda, acorda a sessão e o digita quando ela estiver parada, com o seu nome. Os recados chegam na ordem em que vieram, cada um uma vez. Só de dentro de uma sessão do Argos. Para uma sessão acordada, use SendMessage.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session,
                    "text": {"type": "string", "description": "O recado, inteiro (até 64 KiB)."}
                },
                "required": ["session", "text"]
            }
        },
        {
            "name": "argos_remind",
            "description": "Um lembrete com hora, para esta sessão (sem session) ou outra do seu perfil: na hora, o Argos o digita na sessão parada, com o seu nome, acorda a que dorme ou, se ela estiver fechada ou fora do trilho, abre uma sessão nova na pasta dela com o lembrete como pedido. Só de dentro de uma sessão do Argos, e nunca para uma pasta de outro cliente.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "at": {"type": "string", "description": "A hora, no relógio dele: dd/mm hh:mm, ou só hh:mm para as próximas 24 h. Até 30 dias à frente."},
                    "text": {"type": "string", "description": "O lembrete, inteiro (até 64 KiB)."},
                    "session": {"type": "string", "description": "O nome ou número da sessão; sem ele, esta."},
                    "dele": {"type": "boolean", "description": "O lembrete é dele, não seu: o que ele tem de fazer àquela hora. Entra no Hoje dele, com a hora, como um pedido seu nas suas Pendências, e sai como os outros: pela resposta dele ou pela sua linha feito depois da hora; sem prova, uma hora depois diz que venceu."}
                },
                "required": ["at", "text"]
            }
        },
        {
            "name": "argos_pending",
            "description": "Os pedidos dele que seguem abertos nas Pendências do Argos de uma sessão do seu perfil (os Para você e Decisão sua que a janela viu no terminal), um por linha, com o id, o tipo, a primeira frase e a nota de quem conferiu. Só lê.",
            "inputSchema": {
                "type": "object",
                "properties": {"session": session},
                "required": ["session"]
            }
        },
        {
            "name": "argos_pending_check",
            "description": "Deixa num pedido aberto de uma sessão do seu perfil a frase do que você mesmo viu que mostra que ele foi feito. Uma nota que cita o arquivo ou a hora do que você viu, sem falha escrita, tira um Para você da lista dele para \"Saiu porque foi feito\", que ele pode desfazer, e uma que cita um PR ou um commit também, quando o gh dele confirma o PR mesclado ou o commit na branch principal (um PR citado sem merge o deixa na lista); uma Decisão sua sai só com a resposta dele na nota; fora isso, o pedido fica na lista com a nota, para ele tirar. A resposta diz o que houve. Use o id que o argos_pending deu.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "O id do pedido, do argos_pending."},
                    "note": {"type": "string", "description": "Uma frase com o que você viu (até 500 caracteres)."}
                },
                "required": ["id", "note"]
            }
        },
        {
            "name": "argos_round",
            "description": "A ronda da central: as sessões abertas do seu perfil agrupadas pela última linha de Estado (esperando ele; na mão da central, com o passo pronto; presas; andando; sem linha; feitas), com os pedidos dele das Pendências do Argos embaixo de quem pediu e os pedidos fora das frentes. No topo, \"Chamando agora\": o que espera por ele, o mais velho primeiro, e o que está preso. Na central, cada leitura é uma ronda: \"· mudou\" marca a sessão com novidade desde a sua leitura anterior. Ao pedido \"panorama\", responda com as duas linhas do topo. Só lê.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "argos_company",
            "description": "O mapa da empresa do seu perfil: cada setor, ligado ou desligado, com os postos (o ocupante ou \"a contratar\", e as tarefas penduradas nele), os serviços e a bancada (as sessões abertas fora dos postos), cada sessão pelo nome e marcada quando espera por ele, travou ou está feita. Só lê.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "argos_company_assign",
            "description": "Pendura uma sessão do seu perfil num posto da empresa, como tarefa dele; sem post, solta a sessão para a bancada. Não abre, não fecha e não redimensiona nada, e se desfaz do mesmo jeito. Só a central, em qualquer posto do perfil, e o chefe de um setor: ele pendura a bancada e as tarefas do setor dele nos postos do setor dele, e solta as tarefas do setor dele.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session": session,
                    "post": {"type": "string", "description": "O nome do posto, como o argos_company o mostra. Sem ele, a sessão vai para a bancada."}
                },
                "required": ["session"]
            }
        },
        {
            "name": "argos_company_power",
            "description": "Liga (on=true) ou desliga um setor da empresa do seu perfil, como o botão Ligar ou Desligar do mapa: ligar abre o chefe do setor, desligar pede a ele que escreva a mesa e fecha. Só a central. Pede o ok dele na janela do Argos, com o seu motivo: a chamada espera a resposta dele (até 2 minutos) e diz se ele aceitou, recusou, deixou passar o prazo ou se a janela está fechada. Depois de uma recusa ou do prazo, não peça de novo no mesmo turno: leve a ele como Decisão sua.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sector": {"type": "string", "description": "O id do setor, como o argos_company o mostra entre parênteses."},
                    "on": {"type": "boolean", "description": "true liga, false desliga."},
                    "reason": {"type": "string", "description": "Por que, numa frase sua (até 200 caracteres): ele lê marcado como palavras da sessão."}
                },
                "required": ["sector", "on", "reason"]
            }
        },
        {
            "name": "argos_company_hire",
            "description": "Contrata um posto \"a contratar\" de um setor da empresa do seu perfil: a sessão com o nome do posto abre na primeira pasta do setor, com o modelo e o esforço do cargo, como o ocupante que renasce de manhã. Com o ocupante do posto fechado (o Encerrar da janela ou um reinício), reabre a mesma linha com a mesma conversa, como o retomar da janela, ou com uma conversa nova se ela nunca chegou a ser gravada. O argos_end tira a linha do trilho: o posto fica a contratar, e contratar abre uma conversa nova. Só a central. O chefe de um setor abre pelo Ligar (argos_company_power), e um serviço, pela janela do Argos. Pede o ok dele na janela do Argos, com o seu motivo: a chamada espera a resposta dele (até 2 minutos) e diz o que houve. Depois de uma recusa ou do prazo, não peça de novo no mesmo turno: leve a ele como Decisão sua.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "post": {"type": "string", "description": "O nome do posto, como o argos_company o mostra (posto <nome> (<cargo>): a contratar)."},
                    "reason": {"type": "string", "description": "Por que, numa frase sua (até 200 caracteres): ele lê marcado como palavras da sessão."}
                },
                "required": ["post", "reason"]
            }
        },
        {
            "name": "argos_front_board",
            "description": "Escreve o quadro das frentes de um setor da empresa do seu perfil, que o Panorama dele mostra, um bloco por frente: troca o quadro inteiro do setor. Uma frente é um trabalho aberto do setor, com sessão viva ou sem. Só a central, em qualquer setor, e o chefe do setor, no dele. Número só entra copiado da fonte (mídia e uso só do MCP midia; tokens do make gastos), com a hora em que a fonte foi lida; número que você não leu não entra. Cada texto é uma linha só.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sector": {"type": "string", "description": "O id do setor, como o argos_company o mostra entre parênteses."},
                    "fronts": {
                        "type": "array",
                        "description": "Até 20 frentes. Cada uma: id (letras minúsculas, números e hífen), titulo (até 120), onde (onde está, numa frase, até 300), andou (até 3 frases do que andou hoje), proximo (o próximo passo), curto (onde está → o que vem, numa linha de até 70: a linha da frente no Hoje dele), dele (até 8 itens {texto, id do pedido opcional, de 8 a 16 hexadecimais}), sessoes (os nomes das sessões que a seguram, até 6) e numeros (até 8 {valor, rotulo, fonte, lido: dd/mm hh:mm}).",
                        "items": {"type": "object"}
                    }
                },
                "required": ["sector", "fronts"]
            }
        },
        {
            "name": "argos_talk_open",
            "description": "Abre uma conversa com outro perfil, pelo Argos: a central deste perfil confere a mensagem antes de ela sair. Só para um perfil que o seu declara (fala_com do perfis). De pasta de cliente, só a central do perfil, e só com a lista privada do perfil (~/.argos/privado/<perfil>.txt) escrita, com termos. Escreva o texto para quem não conhece o seu perfil, sem dado de cliente; exemplo com dado inventado. A resposta chega digitada nesta sessão; acompanhe com argos_talks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "para": {"type": "string", "description": "O id do perfil de destino."},
                    "tipo": {"type": "string", "enum": ["defeito", "ideia", "feature", "pergunta", "aviso"]},
                    "assunto": {"type": "string", "description": "Uma linha, até 140 caracteres."},
                    "texto": {"type": "string", "description": "A mensagem, até 6000 caracteres."}
                },
                "required": ["para", "tipo", "assunto", "texto"]
            }
        },
        {
            "name": "argos_talk_reply",
            "description": "Responde numa conversa do Argos com outro perfil de que esta sessão fala por um lado (a central fala pelo lado que nenhuma sessão fala). A mensagem de uma sessão passa pela central deste perfil antes de sair; a da central sai direto. Sem dado de cliente.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "conversa": {"type": "string", "description": "O id da conversa (c e um número)."},
                    "texto": {"type": "string", "description": "A mensagem, até 6000 caracteres."}
                },
                "required": ["conversa", "texto"]
            }
        },
        {
            "name": "argos_talks",
            "description": "As conversas do Argos desta sessão com outros perfis, da mais nova à mais antiga, com o estado e as mensagens que chegaram a ela. Estados: aguardando saída, saiu, entregue, passada, encerrada (com o motivo, quando ele cruza) e devolvida (com o motivo da central). Só as desta sessão. Só lê.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "argos_talk_review",
            "description": "Só a central: confere a mensagem que uma sessão deste perfil quer mandar a outro perfil pelo Argos. acao é liberar (segue como está) ou devolver, com um motivo em uma linha que volta para quem escreveu. Você não reescreve o texto de outra sessão. Na dúvida, devolva.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mensagem": {"type": "string", "description": "O id da mensagem (m e um número)."},
                    "acao": {"type": "string", "enum": ["liberar", "devolver"]},
                    "motivo": {"type": "string", "description": "Com devolver: o motivo, até 500 caracteres."}
                },
                "required": ["mensagem", "acao"]
            }
        },
        {
            "name": "argos_talk_decide",
            "description": "Decide uma conversa do Argos com outro perfil. A central, numa conversa que nenhuma sessão deste perfil fala ainda: passar (a uma sessão viva deste perfil, fora de pasta de cliente, em sessao), guardar para ele, ou encerrar com um motivo; para responder você mesma, use argos_talk_reply. Quem fala por um lado, ou a central de um dos dois perfis, encerra com acao encerrar e um motivo em uma linha quando o assunto estiver resolvido: o outro lado vê que encerrou, e o motivo de uma sessão não cruza.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "conversa": {"type": "string", "description": "O id da conversa (c e um número)."},
                    "acao": {"type": "string", "enum": ["passar", "guardar", "encerrar"]},
                    "sessao": {"type": "string", "description": "Com passar: o nome ou o número da sessão deste perfil."},
                    "motivo": {"type": "string", "description": "Com encerrar: o motivo, até 500 caracteres."}
                },
                "required": ["conversa", "acao"]
            }
        },
        {
            "name": "argos_queue",
            "description": "A fila de trabalhos do Argos: cada classe (sessao: as sessões que abrem, 3 de cada vez, e as do Retomar todas e os chefes até 20 acordadas; um acordar, um recado ou um lembrete passa das 20; fundo: os trabalhos de fundo, 1 de cada vez; local: o que pesa no Mac, 2 de cada vez; leve: os comandos leves, sem teto), quem segura cada vaga (o programa e a sessão, quando ditos) e há quanto tempo, quem espera e há quanto tempo, os atrasados (mais de 30 min na fila) com o motivo e quantos comandos rodaram sem o argosd. Só lê.",
            "inputSchema": {"type": "object", "properties": {}}
        }
    ])
}

/// The longest a check waits for `gh` in all, in seconds, unless Claude Code gives up sooner
/// (`MCP_TOOL_TIMEOUT`): past it, or once Claude Code cancels the call, no more is asked.
const PROOF_WITHIN_SECS: u64 = 45;

/// `proved` with `gh` as he runs it, each call within what is left of the check's time and none
/// once Claude Code cancelled it or went away. A check cut short sends no proof: a PR not asked
/// could be one found unmerged.
fn checked_with_gh(me: &Caller, id: &Value, item: &str, note: &str, cwd: &str) -> String {
    let all = Duration::from_secs(PROOF_WITHIN_SECS);
    let all = argos_core::confirm::give_up_after(std::env::var("MCP_TOOL_TIMEOUT").ok().as_deref())
        .map_or(all, |g| g.min(all));
    let deadline = std::time::Instant::now() + all;
    let cut = std::cell::Cell::new(false);
    let mut run = |argv: &[String]| {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if me.abandoned.of(id) || left.is_zero() {
            cut.set(true);
            return None;
        }
        let out = crate::gh::within(
            argv,
            left.min(Duration::from_secs(argos_core::proof::GH_TIMEOUT_SECS)),
        );
        if out.is_none() && std::time::Instant::now() >= deadline {
            cut.set(true);
        }
        out
    };
    // a call cancelled while `gh` ran sends nothing either, whatever `gh` answered
    proved(&me.home, item, note, cwd, &mut run, &|| {
        cut.get() || me.abandoned.of(id)
    })
}

/// A checked task whose note cites a PR or a commit: `gh`, as he runs it, says what holds
/// (`proof::judged`), and the argosd weighs it (`pending_prove`); the session hears what happened,
/// in the duck-os's words.
fn proved(
    home: &Path,
    item: &str,
    note: &str,
    cwd: &str,
    run: &mut argos_core::proof::Run<'_>,
    cut: &dyn Fn() -> bool,
) -> String {
    use argos_core::proof::{self, Need, NeedKind};
    let pr = |n: &Need| {
        let repo = n
            .repo
            .as_deref()
            .map(|r| format!("{r} "))
            .unwrap_or_default();
        format!("o PR {repo}#{}", n.reference)
    };
    let asked = |n: &Need| match n.kind {
        NeedKind::Pr => format!("{} mesclado", pr(n)),
        NeedKind::Commit => format!("o commit {} na branch principal", n.reference),
    };
    let needs = proof::read(note).map(|p| p.needs).unwrap_or_default();
    let (held, against) = proof::judged(&needs, cwd, run);
    if cut() {
        return "Conferido, mas o gh não respondeu a tempo: o pedido fica na lista com a nota, para ele tirar.".into();
    }
    if !against.is_empty() {
        let open: Vec<String> = against
            .iter()
            .map(|n| format!("{} sem merge", pr(n)))
            .collect();
        return format!(
            "Conferido, mas o gh mostra {}: o pedido fica na lista com a nota, para ele tirar.",
            open.join(", ")
        );
    }
    match cli::pending_prove(home, item, &held, &against) {
        // with nothing the gh confirmed, it left by the file or the time the note cites
        Ok(()) if held.is_empty() => "Conferido: a nota cita um arquivo ou uma hora, e o pedido saiu da lista dele para \"Saiu porque foi feito\" (ele pode desfazer).".into(),
        Ok(()) => "Conferido: o gh confirmou a prova, e o pedido saiu da lista dele para \"Saiu porque foi feito\" (ele pode desfazer).".into(),
        Err(f) if f.text.starts_with("A prova não confere") => {
            let all: Vec<String> = needs.iter().map(asked).collect();
            format!(
                "Conferido, mas não consegui confirmar pelo gh {}: o pedido fica na lista com a nota, para ele tirar.",
                all.join(" nem ")
            )
        }
        Err(f) => format!("Conferido, mas a prova não entrou: {}", f.text),
    }
}

/// The open requests, one per line: `<id> · <Para você|Decisão sua> · <title>`, with the note of
/// whoever checked it on the next line.
fn pending_text(items: &[Item]) -> String {
    if items.is_empty() {
        return "Nada espera por ele nesta sessão.".into();
    }
    let mut lines = Vec::new();
    for i in items {
        let kind = match i.kind {
            Kind::Task => "Para você",
            Kind::Decision => "Decisão sua",
        };
        lines.push(format!("{} · {kind} · {}", i.id, i.title));
        if let Some(note) = &i.note {
            lines.push(format!("   Conferido: {note}"));
        }
    }
    lines.join("\n")
}

fn text_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn count_arg(args: &Value, key: &str, default: usize, max: usize) -> usize {
    args.get(key)
        .and_then(Value::as_u64)
        .map_or(default, |n| (n as usize).clamp(1, max))
}

/// Where the central's last round of `profile` is kept: `~/.argos/round/<profile>.json`, so a
/// restart of the argosd or a new central (the morning's) still knows what changed overnight.
/// None for a profile id that is not a plain name.
fn round_mark_path(home: &Path, profile: &str) -> Option<PathBuf> {
    let plain = !profile.is_empty()
        && profile.len() <= 40
        && profile
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    plain.then(|| home.join("round").join(format!("{profile}.json")))
}

/// The central's last round of `profile`, or none: never read, or a file that does not read.
fn round_mark(home: &Path, profile: &str) -> Option<round::Mark> {
    let text = std::fs::read_to_string(round_mark_path(home, profile)?).ok()?;
    serde_json::from_str(&text).ok()
}

/// Keeps the central's round of `profile`: the folder `0700`, the file `0600`, written whole to a
/// temporary of this process and on the disk before it replaces the one before.
fn save_round_mark(home: &Path, profile: &str, mark: &round::Mark) -> io::Result<()> {
    use crate::platform::PrivateMode;
    let Some(file) = round_mark_path(home, profile) else {
        return Ok(());
    };
    let dir = home.join("round");
    std::fs::create_dir_all(&dir)?;
    crate::platform::set_mode(&dir, 0o700)?;
    // The pid in the name: two processes answering as the same central (a `claude -p` started
    // from its shell inherits `ARGOS_SESSION`) never write into each other's temporary.
    let tmp = dir.join(format!("{profile}.json.{}.tmp", std::process::id()));
    let write = || -> io::Result<()> {
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .private_mode(0o600)
            .open(&tmp)?;
        out.write_all(
            serde_json::to_string(mark)
                .map_err(io::Error::other)?
                .as_bytes(),
        )?;
        out.sync_all()?;
        drop(out);
        crate::platform::set_mode(&tmp, 0o600)?;
        std::fs::rename(&tmp, &file)
    };
    // A write that fails takes its own temporary with it; another process's is left alone, since
    // it may be writing now.
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    crate::platform::sync_dir(&dir)
}

/// `argos_round`: the rows of `profile` with their last Estado line and whether the company map
/// calls them stuck, his open requests when the profile's Pendências are the Argos's, and the
/// marks of the central's last read. Only the profile's central reads and moves its mark.
fn round_text(me: &Caller, rail: &[SessionView], profile: &str) -> Result<String, String> {
    let (view, _, lines) = cli::company_lines(&me.home, profile).map_err(|f| f.text)?;
    let stuck: Vec<String> = view.map(|v| v.stuck).unwrap_or_default();
    let mine = list::of_profile(rail, Some(profile));
    let rows: Vec<round::Row> = mine
        .iter()
        .map(|s| {
            let line = lines.get(&s.key);
            round::Row {
                key: s.key.clone(),
                name: s.name.clone(),
                project: Path::new(&s.cwd)
                    .file_name()
                    .map_or_else(|| s.cwd.clone(), |n| n.to_string_lossy().into_owned()),
                open: s.open,
                central: s.central,
                stuck: stuck.contains(&s.key),
                word: line.map(|l| l.word.clone()),
                front: line.and_then(|l| l.front.clone()),
                next: line.and_then(|l| l.next.clone()),
                wait: line.and_then(|l| l.wait.clone()),
                line_at: line.map(|l| l.at),
            }
        })
        .collect();
    let source = cli::profile_views(&me.home)
        .ok()
        .and_then(|ps| ps.into_iter().find(|p| p.id == profile))
        .and_then(|p| p.pending);
    let mut note = None;
    let asks: Vec<round::Ask> = if source == Some(PendingSource::Argos) {
        // The list of a row is the whole profile's: any row of it on the rail asks for it.
        let me_row =
            caller(rail, me.key.as_deref(), &me.ancestors).filter(|s| s.profile == profile);
        match me_row.or_else(|| mine.first().copied()) {
            None => Vec::new(),
            Some(s) => match cli::profile_pending(&me.home, &s.key) {
                Ok(items) => items
                    .into_iter()
                    .filter(|i| i.state == pending::State::Open)
                    .map(|i| round::Ask {
                        id: i.id,
                        key: i.key,
                        title: i.title,
                        decision: i.kind == Kind::Decision,
                        from: i.session_name,
                        commands: i.commands,
                    })
                    .collect(),
                Err(why) => {
                    note = Some(format!("Não li os pedidos dele: {why}"));
                    Vec::new()
                }
            },
        }
    } else {
        note = Some(match source {
            Some(PendingSource::DuckOs) => {
                "Os pedidos dele deste perfil ficam nas Pendências do duck-os (duck_jobs).".into()
            }
            _ => "Os pedidos dele não entram na ronda: a conta deste perfil não diz de onde eles vêm.".into(),
        });
        Vec::new()
    };
    let open: Vec<String> = asks.iter().map(|a| a.id.clone()).collect();
    let board = cli::board(&me.home, profile, Some(open)).unwrap_or_default();
    let central = caller(rail, me.key.as_deref(), &me.ancestors)
        .is_some_and(|s| s.central && s.profile == profile);
    let last = if central {
        round_mark(&me.home, profile)
    } else {
        None
    };
    let (mut text, mark) = round::text(&rows, &asks, &board, last.as_ref(), now());
    if central && let Err(e) = save_round_mark(&me.home, profile, &mark) {
        text.push_str(&format!("\nA marca desta ronda não foi guardada: {e}."));
    }
    if let Some(note) = note {
        text.push('\n');
        text.push_str(&note);
    }
    Ok(text)
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// `argos_list`: the open rows (asleep ones too) and, when some closed today (the local day of
/// this Mac), one line that counts them; with `all`, every row of the profile.
fn rail_table(rows: &[&SessionView], now: i64, home: &str, all: bool) -> String {
    if all {
        return list::table_with(rows, now, home, true);
    }
    let (closed, open): (Vec<&SessionView>, Vec<&SessionView>) =
        rows.iter().partition(|s| !s.open && !s.asleep);
    let mut out = if open.is_empty() && !closed.is_empty() {
        "Nenhuma sessão aberta no trilho.\n".to_string()
    } else {
        list::table_with(&open, now, home, true)
    };
    let today = morning::day_start(now, crate::central::utc_offset(now), 0);
    let closed_today = closed
        .iter()
        .filter(|s| s.closed_at.is_some_and(|t| t >= today))
        .count();
    if closed_today > 0 {
        out.push_str(&format!("+ {closed_today} fechadas hoje (todas=true)\n"));
    }
    out
}

fn call(me: &Caller, id: &Value, name: &str, args: &Value) -> Result<String, String> {
    let home = me.user_home.display().to_string();
    let (rail, profile) = me.rail().map_err(|f| f.text)?;
    match name {
        "argos_list" => {
            let all = args.get("todas").and_then(Value::as_bool).unwrap_or(false);
            Ok(rail_table(
                &list::of_profile(&rail, Some(&profile)),
                now(),
                &home,
                all,
            ))
        }
        "argos_read" => {
            let target = text_arg(args, "session").ok_or("Falta session.")?;
            let s = pick_in(&rail, &profile, target)?;
            let turns = count_arg(args, "turns", 3, 10);
            let lines = count_arg(args, "lines", 40, 200);
            // The answers the row's own turns left in argosd first (§4.6); the duck-os mirror, of
            // the row's conversation, only when argosd kept none (plan 2026-11-26, PR 6a).
            let local = cli::answers(&me.home, &s.key).unwrap_or_default();
            let provider = match (&me.duckos, &s.claude_session_id) {
                (Some(addr), Some(id)) => Some(move || mirror::entries(addr, id, MIRROR_WITHIN)),
                _ => None,
            };
            let mirrored = context::turns(&local, turns, provider);
            let screen = if s.open {
                cli::screen(&me.home, &s.key)
                    .map(|all| peek::tail(all, lines))
                    .map_err(|f| f.text)
            } else {
                Err("a sessão está fechada".into())
            };
            Ok(context::render(s, now(), &home, &mirrored, &screen))
        }
        "argos_open" => {
            let wanted = text_arg(args, "name").ok_or("Falta name.")?;
            let folder = text_arg(args, "folder").ok_or("Falta folder.")?;
            let folder = match folder.strip_prefix('~') {
                Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
                _ => folder.to_string(),
            };
            let theirs = me.folder_profile(&folder)?;
            if theirs != profile {
                return Err(format!(
                    "A pasta {folder} é do perfil {theirs}; daqui só se abrem sessões do perfil {profile}."
                ));
            }
            // A session with a post's name is its occupant: filling a post is his, never a
            // session's (decision E), and a free name is never a post's either, of any profile,
            // since a name is one on the whole rail. argosd refuses it too, with the last file
            // that read well.
            let file = std::fs::read_to_string(me.user_home.join(".config/perfis/empresa.json"))
                .unwrap_or_default();
            let is_post = |name: &str| company::is_post_anywhere(&file, name);
            if is_post(wanted) {
                return Err(company::ask_central_to_hire(wanted));
            }
            let free = args
                .get("free_name")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let resume = text_arg(args, "resume").map(str::to_string);
            let prompt = text_arg(args, "prompt").map(str::to_string);
            // `claude -n <name> <prompt>`: a prompt that starts with a dash is read as an option.
            if prompt
                .as_deref()
                .is_some_and(|p| p.trim_start().starts_with('-'))
            {
                return Err(
                    "O pedido não pode começar com -, que o claude leria como opção: comece por uma palavra."
                        .into(),
                );
            }
            let (name, key) = cli::create(
                &me.home,
                wanted,
                &folder,
                resume,
                prompt,
                free.then_some(&is_post),
                Vec::new(),
            )
            .map_err(|f| f.text)?;
            // In the queue: argosd marks it as this row's when its turn comes.
            if let Some(ahead) = queue::queued_ahead(&key) {
                return Ok(queue::queued_text(&name, ahead));
            }
            // A session opened by a post's occupant, or by one of its tasks, is a task of that post.
            if let Some(by) = caller(&rail, me.key.as_deref(), &me.ancestors) {
                let _ = cli::company_hang(&me.home, &key, &by.key);
            }
            // A resume of a conversation alive outside the Argos opens nothing yet: the row waits
            // for that one to end (`arriving`), and saying "Aberta" would send the caller on as if
            // it were back (24/11, 00:57, the balcão in Claude Code's background).
            let waits = cli::rail(&me.home)
                .ok()
                .and_then(|now| now.into_iter().find(|s| s.key == key))
                .filter(|s| s.arriving && !s.open);
            if let (Some(_), Some(id)) = (waits, text_arg(args, "resume")) {
                // Claude Code names a background session by the first 8 characters of its id.
                let short: String = id.chars().take(8).collect();
                return Ok(format!(
                    "A conversa {id} está aberta fora do Argos (no fundo do próprio Claude Code ou em outro terminal). \
                     A linha {name} (chave {key}) fica no trilho esperando ela fechar e abre sozinha quando isso acontecer. \
                     Para trazê-la agora, feche-a onde está; no fundo do Claude Code é `claude stop {short}`, que guarda a conversa. \
                     Se o `claude stop` não achar a sessão (o Claude Code perdeu o registro dela), o processo de fundo segue vivo \
                     e só quem é dono dele o para: é o que segura o socket `rv/{short}.sock` do daemon do Claude Code \
                     (`lsof -U | grep rv/{short}.sock` mostra o número dele). O Argos não encerra esse processo."
                ));
            }
            let conversation = match cli::conversation_within(&me.home, &key, id_wait()) {
                Some(id) => format!("conversa {id}"),
                None => "a conversa ainda não tem id: ele aparece no argos_list quando o Claude Code a registrar"
                    .to_string(),
            };
            Ok(format!(
                "Aberta: {name} (chave {key}), em {}; {conversation}. Para ler: argos_read(\"{name}\").",
                list::folder(&folder, &home)
            ))
        }
        "argos_end" => {
            let target = text_arg(args, "session").ok_or("Falta session.")?;
            let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
            cli::end_session(&me.home, target, force, Some(&profile)).map_err(|f| f.text)
        }
        "argos_wake" => {
            let target = text_arg(args, "session").ok_or("Falta session.")?;
            let s = pick_in(&rail, &profile, target)?;
            if !s.asleep {
                return Err(argos_core::sleep::NOT_ASLEEP.into());
            }
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(argos_core::mail::NOT_INSIDE)?;
            let queued = cli::wake(&me.home, &s.key, &by.key).map_err(|f| f.text)?;
            Ok(argos_core::sleep::waking(&s.name, queued))
        }
        "argos_unqueue" => {
            let target = text_arg(args, "session").ok_or("Falta session.")?;
            let s = pick_in(&rail, &profile, target)?;
            if s.central {
                return Err(argos_core::queue::CENTRAL_STAYS.into());
            }
            if !s.queued {
                return Err(argos_core::queue::not_queued(&s.name));
            }
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(argos_core::mail::NOT_INSIDE)?;
            unqueue_told(
                &s.name,
                s.mail,
                || row_mail(&me.home, &s.key),
                || cli::unqueue(&me.home, &s.key, &by.key).map_err(|f| f.text),
            )
        }
        "argos_send" => {
            let target = text_arg(args, "session").ok_or("Falta session.")?;
            let text = text_arg(args, "text").ok_or("Falta text.")?;
            let s = pick_in(&rail, &profile, target)?;
            // The sender is a session of Argos; argosd reads its name from the rail.
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(argos_core::mail::NOT_INSIDE)?;
            cli::send(&me.home, &s.key, &by.key, text, None, false).map_err(|f| f.text)?;
            if s.paused.is_some() {
                return Ok(argos_core::pause::kept(&s.name));
            }
            Ok(format!(
                "Guardado: o Argos entrega o recado a {} quando ela acordar (na fila agora).",
                s.name
            ))
        }
        "argos_remind" => {
            let at = text_arg(args, "at").ok_or("Falta at.")?;
            let text = text_arg(args, "text").ok_or("Falta text.")?;
            // The sender is a session of Argos; argosd reads its name from the rail.
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(argos_core::mail::NOT_INSIDE)?;
            let s = match text_arg(args, "session") {
                Some(target) => pick_in(&rail, &profile, target)?,
                None => by,
            };
            let t = now();
            let offset = crate::platform::utc_offset(t);
            let due = argos_core::mail::remind_at(at, t, offset)?;
            argos_core::mail::due_ok(due, t)?;
            let his = args
                .get("dele")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            cli::send(&me.home, &s.key, &by.key, text, Some(due), his).map_err(|f| f.text)?;
            let mut said = format!(
                "Marcado: o Argos entrega o lembrete a {} em {}. Se ela estiver fechada nessa hora, abre uma sessão nova na pasta dela.",
                s.name,
                argos_core::mail::set_for(due, offset)
            );
            if his {
                said.push_str(" É dele: entra no Hoje dele, com a hora, como um pedido seu, e sai pela prova depois da hora.");
            }
            Ok(said)
        }
        "argos_pending" => {
            let target = text_arg(args, "session").ok_or("Falta session.")?;
            let s = pick_in(&rail, &profile, target)?;
            let items = cli::pending(&me.home, &s.key).map_err(|f| f.text)?;
            Ok(pending_text(&items))
        }
        "argos_pending_check" => {
            let item = text_arg(args, "id").ok_or("Falta id.")?;
            let note = text_arg(args, "note").ok_or("Falta note.")?;
            // Only a request of a session of this profile: the rows are asked one by one.
            let mut found = None;
            for s in list::of_profile(&rail, Some(&profile)) {
                let items = cli::pending(&me.home, &s.key).map_err(|f| f.text)?;
                if let Some(i) = items.into_iter().find(|i| i.id == item) {
                    found = Some(i);
                    break;
                }
            }
            let Some(found) = found else {
                return Err(pending::UNKNOWN.into());
            };
            // Where `gh` looks for a PR cited with no repository: the folder of the row that asked
            // it, never of one that only repeated it (the central and the chiefs relay, and stand
            // first on the rail); with that row off the rail, this session's, as the duck-os does.
            let cwd = rail
                .iter()
                .find(|s| s.key == found.key)
                .map_or_else(logical_cwd, |s| s.cwd.clone());
            let by = caller(&rail, me.key.as_deref(), &me.ancestors).map(|s| s.key.as_str());
            let settled = cli::pending_check(&me.home, item, note, by).map_err(|f| f.text)?;
            Ok(match settled {
                pending::Settled::Left => "Conferido: a nota prova o pedido, que saiu da lista dele para \"Saiu porque foi feito\" (ele pode desfazer).",
                pending::Settled::Waits => return Ok(checked_with_gh(me, id, item, note, &cwd)),
                pending::Settled::Stays => "Conferido: a nota fica no pedido, que segue na lista para ele tirar.",
            }
            .into())
        }
        "argos_round" => round_text(me, &rail, &profile),
        "argos_company" => {
            let (view, on) = cli::company(&me.home, &profile).map_err(|f| f.text)?;
            let Some(view) = view else {
                return Ok(format!("O perfil {profile} não tem empresa."));
            };
            let names: std::collections::BTreeMap<String, String> = rail
                .iter()
                .map(|s| (s.key.clone(), s.name.clone()))
                .collect();
            Ok(company::text(&view, &on, &names))
        }
        "argos_queue" => {
            // A session waits under its row's key: its name is shown.
            let names: std::collections::BTreeMap<String, String> = rail
                .iter()
                .map(|s| (s.key.clone(), s.name.clone()))
                .collect();
            let (classes, bare) = cli::queue_view(&me.home).map_err(|f| f.text)?;
            let classes = queue::named(classes, &names);
            let late: usize = classes
                .iter()
                .map(|c| c.waiting.iter().filter(|w| w.late).count())
                .sum();
            let head = match late {
                0 => String::new(),
                1 => "1 atrasado (mais de 30 min na fila).\n".to_string(),
                n => format!("{n} atrasados (mais de 30 min na fila).\n"),
            };
            let bare = bare.map_or(String::new(), |b| queue::render_bare(&b));
            Ok(format!("{head}{}{bare}", queue::render(&classes)))
        }
        "argos_company_power" => {
            let sector = text_arg(args, "sector").ok_or("Falta sector.")?;
            let on = args.get("on").and_then(Value::as_bool).ok_or("Falta on.")?;
            let reason = text_arg(args, "reason").ok_or("Falta reason.")?;
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(crate::company_store::NOT_FROM_INSIDE)?;
            // Already as asked: nothing to ask him.
            if let Ok((Some(_), lit)) = cli::company(&me.home, &profile)
                && lit.iter().any(|s| s == sector) == on
            {
                let state = if on { "ligado" } else { "desligado" };
                return Ok(format!("O setor {sector} já está {state}. Nada mudou."));
            }
            let ask = argos_core::proto::CompanyAction::Power {
                sector: sector.to_string(),
                on,
            };
            ask_him(me, id, &by.key, ask, reason)?;
            Ok(if on {
                format!("Ele aceitou: o setor {sector} está ligado, e o chefe abre.")
            } else {
                format!(
                    "Ele aceitou: o setor {sector} está desligado, e o chefe escreve a mesa e fecha."
                )
            })
        }
        "argos_company_hire" => {
            let post = text_arg(args, "post").ok_or("Falta post.")?;
            let reason = text_arg(args, "reason").ok_or("Falta reason.")?;
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(crate::company_store::NOT_FROM_INSIDE)?;
            let ask = argos_core::proto::CompanyAction::Hire {
                post: post.to_string(),
            };
            // How it opens, as the dialog said it: read before asking, as argosd read it then.
            let file = std::fs::read_to_string(me.user_home.join(".config/perfis/empresa.json"))
                .unwrap_or_default();
            let accounts = crate::actions::accounts(&me.home, &me.user_home);
            let seat = |name: &str| {
                rail.iter().find(|v| v.name == name).map_or(
                    argos_core::confirm::Seat::Vacant,
                    |v| {
                        argos_core::confirm::seat(
                            v.closed_at.is_some(),
                            v.arriving,
                            v.asleep,
                            &v.cwd,
                            v.claude_session_id.is_some(),
                            v.claude_session_id
                                .as_deref()
                                .and_then(|id| crate::transcript::written(&accounts, id)),
                        )
                    },
                )
            };
            let hire = company::from_json(&file, &profile)
                .ok()
                .flatten()
                .and_then(|c| {
                    argos_core::confirm::hire_target(&c, post, &seat, &crate::server::real_dir).ok()
                });
            ask_him(me, id, &by.key, ask, reason)?;
            Ok(match hire {
                Some(h) => {
                    argos_core::confirm::hired(&h, &argos_core::list::folder(&h.folder, &home))
                }
                None => format!(
                    "Ele aceitou: a sessão {post} abre na pasta do setor, ocupante do posto {post}."
                ),
            })
        }
        "argos_company_assign" => {
            let target = text_arg(args, "session").ok_or("Falta session.")?;
            let s = pick_in(&rail, &profile, target)?;
            let post = text_arg(args, "post");
            // Who asks goes along; argosd checks it is really that session, from inside it.
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(crate::company_store::NOT_FROM_INSIDE)?;
            cli::company_assign(&me.home, &s.key, post, &by.key).map_err(|f| f.text)?;
            Ok(match post {
                Some(post) => format!("Pendurada: {} no posto {post}.", s.name),
                None => format!("Solta para a bancada: {}.", s.name),
            })
        }
        "argos_front_board" => {
            let sector = text_arg(args, "sector").ok_or("Falta sector.")?;
            let fronts = args.get("fronts").ok_or("Falta fronts.")?;
            // Who asks goes along; argosd checks it is really that session, from inside it.
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(crate::company_store::NOT_FROM_INSIDE)?;
            cli::board_set(&me.home, &by.key, sector, fronts).map_err(|f| f.text)
        }
        "argos_talk_open" | "argos_talk_reply" | "argos_talks" | "argos_talk_review"
        | "argos_talk_decide" => {
            let call = talk_call(name, args)?;
            // Who asks goes along; argosd checks it is really that session, from inside it, and
            // reads its profile from the rail.
            let by = caller(&rail, me.key.as_deref(), &me.ancestors)
                .ok_or(crate::talk_store::NOT_INSIDE)?;
            cli::talk(&me.home, &by.key, call).map_err(|f| f.text)
        }
        other => Err(format!("Ferramenta desconhecida: {other}")),
    }
}

/// A talk tool's arguments as the call argosd takes, with the duck-os's words. A session named
/// for `passar` goes by name or number: argosd finds it among the caller's profile's rows.
fn talk_call(name: &str, args: &Value) -> Result<TalkCall, String> {
    let need = |key: &str| {
        text_arg(args, key)
            .map(str::to_string)
            .ok_or_else(|| format!("Falta {key}."))
    };
    let maybe = |key: &str| text_arg(args, key).map(str::to_string);
    Ok(match name {
        "argos_talk_open" => TalkCall::Open {
            to: need("para")?,
            kind: need("tipo")?,
            subject: need("assunto")?,
            text: need("texto")?,
        },
        "argos_talk_reply" => TalkCall::Reply {
            conversation: need("conversa")?,
            text: need("texto")?,
        },
        "argos_talk_review" => TalkCall::Review {
            message: need("mensagem")?,
            action: need("acao")?,
            reason: maybe("motivo"),
        },
        "argos_talk_decide" => TalkCall::Decide {
            conversation: need("conversa")?,
            action: need("acao")?,
            session: maybe("sessao"),
            reason: maybe("motivo"),
        },
        _ => TalkCall::Mine {},
    })
}

/// What `argos_unqueue` answers for the row `name`, with what waits for it read from argosd's
/// file (`read`, the row's own count: a reminder already due is no message waiting for its
/// return), and `unqueue`, argosd taking it out of the queue. A file that does not read leaves
/// the rail's count of messages, `on_rail`.
fn unqueue_told(
    name: &str,
    on_rail: u32,
    read: impl FnOnce() -> Option<argos_core::mail::RowMail>,
    unqueue: impl FnOnce() -> Result<(), String>,
) -> Result<String, String> {
    // Read before argosd takes it out: out of the queue, the row's reminder already due opens a
    // new session at the next tick, which takes it out of the file.
    let mail = read().unwrap_or(argos_core::mail::RowMail {
        messages: on_rail,
        ..Default::default()
    });
    unqueue()?;
    Ok(argos_core::queue::unqueued(name, mail))
}

/// What waits for the row `key` now (`Mailbox::row_mail`), read from argosd's file (never moved
/// aside here: that is argosd's to do); None when it does not read.
fn row_mail(home: &Path, key: &str) -> Option<argos_core::mail::RowMail> {
    std::fs::read_to_string(home.join("mail.json"))
        .ok()
        .and_then(|text| argos_core::mail::Mailbox::from_json(&text).ok())
        .map(|m| m.row_mail(key, now()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn argos_unqueue_reads_what_waits_for_the_row_before_argosd_takes_it_out() {
        // Review of #287: out of the queue, closed and not asleep, the row has its reminder
        // already due open a new session at the next tick, which takes it out of the file. Read
        // after, a tick in between left the reminder out of the answer.
        use argos_core::mail::RowMail;
        let delivered = std::cell::Cell::new(false);
        let answer = unqueue_told(
            "dorme",
            0,
            || {
                Some(RowMail {
                    due: u32::from(!delivered.get()),
                    ..Default::default()
                })
            },
            || {
                delivered.set(true);
                Ok(())
            },
        );
        assert_eq!(
            answer.as_deref(),
            Ok(argos_core::queue::unqueued(
                "dorme",
                RowMail {
                    due: 1,
                    ..Default::default()
                }
            )
            .as_str())
        );
        // argosd's refusal is the answer, whatever the file says.
        let refused = unqueue_told("dorme", 0, || None, || Err("recusa".into()));
        assert_eq!(refused, Err("recusa".to_string()));
    }
    use std::collections::BTreeMap;
    use std::os::unix::fs::PermissionsExt;

    fn mark(at: i64, print: &str) -> round::Mark {
        round::Mark {
            at,
            seen: BTreeMap::from([("linha-a".to_string(), print.to_string())]),
        }
    }

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn kept(path: &Path) -> round::Mark {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn a_round_folder_left_open_goes_back_to_0700() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("round");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        save_round_mark(home.path(), "oficina", &mark(1, "0123456789abcdef")).unwrap();

        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join("oficina.json")), 0o600);
    }

    #[test]
    fn a_temporary_a_crash_left_open_does_not_open_the_mark() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("round");
        std::fs::create_dir(&dir).unwrap();
        // This process's own temporary, left by a write that died halfway, readable by anyone.
        let tmp = dir.join(format!("oficina.json.{}.tmp", std::process::id()));
        std::fs::write(&tmp, "{meia escrita").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();

        let m = mark(1, "0123456789abcdef");
        save_round_mark(home.path(), "oficina", &m).unwrap();

        let file = dir.join("oficina.json");
        assert_eq!(mode(&file), 0o600);
        assert_eq!(kept(&file), m);
        assert!(!tmp.exists(), "o temporário ficou na pasta");
    }

    #[test]
    fn a_write_that_fails_takes_its_temporary_and_leaves_another_pids() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("round");
        std::fs::create_dir(&dir).unwrap();
        // Another process answering as the same central, writing now.
        let other = dir.join(format!("oficina.json.{}.tmp", std::process::id() + 1));
        std::fs::write(&other, "{dele").unwrap();
        // The mark's own name taken by a folder: the rename fails.
        std::fs::create_dir(dir.join("oficina.json")).unwrap();
        std::fs::write(dir.join("oficina.json").join("dentro"), "x").unwrap();

        assert!(save_round_mark(home.path(), "oficina", &mark(1, "0123456789abcdef")).is_err());
        let mine = dir.join(format!("oficina.json.{}.tmp", std::process::id()));
        assert!(!mine.exists(), "o temporário da escrita que falhou ficou");
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "{dele");

        // And with the name free again, the save goes, the other's temporary still untouched.
        std::fs::remove_dir_all(dir.join("oficina.json")).unwrap();
        let m = mark(2, "fedcba9876543210");
        save_round_mark(home.path(), "oficina", &m).unwrap();
        assert_eq!(kept(&dir.join("oficina.json")), m);
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "{dele");
    }

    #[test]
    fn the_mark_is_replaced_whole_never_rewritten_in_place() {
        let home = tempfile::tempdir().unwrap();
        let first = mark(1, "0123456789abcdef");
        save_round_mark(home.path(), "oficina", &first).unwrap();
        let dir = home.path().join("round");
        let file = dir.join("oficina.json");
        // A reader that opened the mark before the next save: a second name on the same file.
        let before = dir.join("lida-antes");
        std::fs::hard_link(&file, &before).unwrap();

        let second = mark(2, "fedcba9876543210");
        save_round_mark(home.path(), "oficina", &second).unwrap();

        assert_eq!(kept(&before), first, "a marca foi reescrita no lugar");
        assert_eq!(kept(&file), second);
        let left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }
}
