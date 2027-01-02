#!/usr/bin/env bash
# Bragnan installer: install, update, back up, restore and remove a Bragnan instance that runs
# with Docker Compose on this machine. Read it before you run it.
#
#   curl -fsSL <release>/install.sh | sudo bash     the quick way (asks its questions on the terminal)
#
#   ./install.sh check                 look at this machine and say what an install would do
#   ./install.sh install [options]     install, or bring an existing install up to date with its
#                                      settings (running it again changes nothing that works)
#   ./install.sh update [--version V]  back up, then move to another release
#   ./install.sh backup                back up the database, the files and (encrypted) the key
#   ./install.sh restore FILE          restore a backup; what it replaces is kept aside
#   ./install.sh component add NAME    turn an optional part on: antivirus, voice, models, sandbox,
#                                      relaynest, search, signal or tunnels
#   ./install.sh component remove NAME turn it off again; its data stays
#   ./install.sh status                containers, health checks and the instance doctor
#   ./install.sh setup-link            a new one-time link to create the first administrator
#   ./install.sh uninstall             stop and remove the containers; the data stays
#   ./install.sh host --sandbox        prepare this server for the code sandbox of a platform
#                                      template (Coolify, Dokploy): gVisor, and the values to set
#   ./install.sh machine               make this server run programs and browsers for a Bragnan that
#                                      is on another one: the sandbox alone, and a code to paste there
#
# What it never does: delete a database, a file or a backup, format or wipe anything, stop or
# reconfigure a service that is not Bragnan's, or print a password. The only thing it ever deletes is
# the models downloaded to this server, with `component remove models --delete-models`. Run `./install.sh help` for
# the options. The documentation is docs/operations/install.md.
set -euo pipefail
umask 077

# Filled in by the release workflow; left as they are in a checkout.
INSTALLER_VERSION="@VERSION@"
RELEASE_BASE_DEFAULT="@RELEASE_BASE@"
IMAGE_PREFIX_DEFAULT="@IMAGE_PREFIX@"
DOCS_URL="@DOCS_URL@"

# Piped into a shell (curl … | bash), this script has no file of its own: it downloads the same
# installer of its release with SHA256SUMS, checks it, and runs that file, so that it can copy
# itself into the install and so that a download cut short never runs half a script. Its questions
# are read from the terminal either way.
#
# Everything from here to the last line is one block: the shell reads all of it before it runs any of
# it. curl has then written the whole script, and an update may replace this file while it runs.
{
  # Before anything else: the tools of these systems are not those this script is written for.
  case "$(uname -s)" in
    Darwin)
      echo "error: this installer is for Linux. A Mac runs Bragnan in one container, with Docker Desktop:" >&2
      echo "       $DOCS_URL/operations/install-mac" >&2
      exit 1 ;;
    MINGW* | MSYS* | CYGWIN*)
      echo "error: this installer is for Linux. On Windows, run it in WSL, or use Docker Desktop:" >&2
      echo "       $DOCS_URL/operations/install-windows" >&2
      exit 1 ;;
  esac

  if [ ! -f "${BASH_SOURCE[0]:-}" ] && [ -z "${BRAGNAN_INSTALLER_REEXEC:-}" ]; then
    case "$INSTALLER_VERSION$RELEASE_BASE_DEFAULT" in
      *@*) echo "error: this copy of the installer is not from a release: save it to a file and run it" >&2; exit 1 ;;
    esac
    command -v curl >/dev/null 2>&1 || { echo "error: curl is needed" >&2; exit 1; }
    self_dir="$(mktemp -d)"
    self_base="$RELEASE_BASE_DEFAULT/v$INSTALLER_VERSION"
    if ! curl -fsSL --proto '=https' --tlsv1.2 -o "$self_dir/install.sh" "$self_base/install.sh" ||
      ! curl -fsSL --proto '=https' --tlsv1.2 -o "$self_dir/SHA256SUMS" "$self_base/SHA256SUMS"; then
      echo "error: could not download the installer from $self_base" >&2
      exit 1
    fi
    (cd "$self_dir" && grep -E '[ *]install\.sh$' SHA256SUMS | sha256sum --check --quiet --status) ||
      { echo "error: the installer of v$INSTALLER_VERSION does not match its SHA256SUMS; nothing was changed" >&2; exit 1; }
    chmod 700 "$self_dir/install.sh"
    if (exec </dev/tty) 2>/dev/null; then
      BRAGNAN_INSTALLER_REEXEC=1 exec bash "$self_dir/install.sh" "$@" </dev/tty
    else
      BRAGNAN_INSTALLER_REEXEC=1 exec bash "$self_dir/install.sh" "$@" </dev/null
    fi
  fi

MIN_COMPOSE="2.20.0"
MASTER_KEY_UID="10001"

# ---------------------------------------------------------------------------------------------
# Output

OUT_TTY=0
[ -t 1 ] && OUT_TTY=1 # known here: link() runs inside $(…), where it is not
if [ "$OUT_TTY" = 1 ] && [ -z "${NO_COLOR:-}" ]; then
  B=$'\033[1m' G=$'\033[32m' Y=$'\033[33m' R=$'\033[31m' D=$'\033[2m' N=$'\033[0m'
else
  B="" G="" Y="" R="" D="" N=""
fi
say() { printf '%s\n' "$*"; }
step() { printf '\n%s==> %s%s\n' "$B" "$*" "$N"; }
ok() { printf '  %s✓%s %s\n' "$G" "$N" "$*"; }
info() { printf '  %s·%s %s\n' "$D" "$N" "$*"; }
# For a program that runs this one (the desktop app, ADR-0231): with --progress, one line for each thing it has to
# know, beside what people read. The part, the warning, what is wrong, the one-time link, the end. Never a secret but
# that link, which is the point of it.
tell() { # part|warning|problem|stopped|link|address|ready [text]
  [ "${PROGRESS:-0}" = 1 ] || return 0
  local text="${2:-}"
  printf '@bragnan %s %s\n' "$1" "${text//$'\n'/ }"
}
warn() {
  printf '  %s!%s %s\n' "$Y" "$N" "$*" >&2
  tell warning "$*"
  WARNINGS+=("$*")
}
fail() {
  printf '  %s✗%s %s\n' "$R" "$N" "$*" >&2
  tell problem "$*"
  PROBLEMS=$((PROBLEMS + 1))
  WRONG="${WRONG:+$WRONG; }$*"
}
die() {
  printf '%serror:%s %s\n' "$R" "$N" "$*" >&2
  tell stopped "$*"
  exit 1
}
have() { command -v "$1" >/dev/null 2>&1; }
placeholder() { case "$1" in @*@) return 0 ;; esac; return 1; }

WARNINGS=() # said again by summary()
PROBLEMS=0
WRONG="" # each of them, for the last line: the app shows that one alone

usage() {
  cat <<'EOF'
Usage: install.sh [command] [options]

Commands: check, install (the default), update, restart, backup, restore FILE,
component add|remove NAME, memory NAME MB|default, main-domain NAME, way-in [NAME|off],
terminal on|off, work pause|resume, status, setup-link, uninstall,
host --sandbox, machine, machine remove, help.

work pause, before you restart this server yourself: what is under way finishes and nothing else
starts, for half an hour at most or until work resume. What people ask meanwhile waits its turn.

update and restart let what is under way finish first, two minutes at most: what is not done by
then goes on afterwards.

host --sandbox prepares this server for the code sandbox when Bragnan runs from a platform
template (Coolify, Dokploy) instead of this installer: it installs gVisor and prints the values
to set on the platform (docs/operations/platforms.md). It installs nothing else.

machine makes this server run programs and browsers for a Bragnan that is on another server
(docs/operations/sandbox-machines.md). It installs the sandbox alone, in /opt/bragnan-machine,
listens on one port, encrypted, and prints the code to paste in Administration, Instance. Run it
again to bring it to another release: it keeps its name, its address and its code. machine remove
stops it.
  --name NAME           what administrators call this machine (default: its host name)
  --address HOST[:PORT] where the other server reaches it (port 8443 when none is given)
  --new-code            make another code: the one before opens nothing any more
  --bind ADDR           address of this machine to listen on (default: all of them)

memory NAME MB gives a service that many megabytes at most, and memory NAME default what Bragnan
gives by itself. Only that service starts again. The services: api, worker, web, voice, models,
antivirus, search, signal. The same is in Administration, Server.

main-domain NAME makes NAME the address of Bragnan (https://NAME, and Caddy's certificate when
Caddy is in front). The previous domain keeps working: Bragnan redirects it to the new one once
it is verified in Administration, Domains (docs/operations/domains.md).

way-in opens Bragnan to people's devices without opening a port: for a server at home, behind a
router (docs/operations/way-in.md). Nothing is needed in the router, nor an address that stays.
Without a name it says how people reach Bragnan now; way-in off goes back.
  way-in tailscale      the devices signed in to your Tailscale reach it, and nobody else
    --public            anyone who has the address reaches the sign-in page (Tailscale Funnel)
    --name NAME         the first word of its address (default bragnan)
  way-in cloudflare --domain NAME
                        anyone who has the address, through a tunnel of your Cloudflare account,
                        where NAME is a domain you have there. Cloudflare can see what goes through
  --key-file FILE       the key Tailscale gives, or the token of the Cloudflare tunnel, in a file.
                        With a terminal it is asked for; Tailscale also signs in with a link
A first install asks too, or takes --way-in tailscale (or cloudflare) with the same options.

terminal on lets administrators open a terminal of this server in Bragnan (Administration, Terminal),
on a computer or a phone. It shows a QR code for an authenticator app, whose code each terminal
asks for: Bragnan never has that key, and cannot run this command by itself. Run it again for
another key: the one before opens nothing any more. terminal off closes those that are open and
forgets the key (docs/operations/server-terminal.md).

Where and how it runs
  --dir DIR             install directory (default /opt/bragnan as root, ~/bragnan otherwise;
                        when this script is the copy inside an install, that install)
  --url URL             the address people type, e.g. https://bragnan.example.org
  --domain NAME         get a certificate with Caddy for NAME (needs ports 80 and 443 free)
  --tls caddy|none      none: you put your own reverse proxy in front (the default without
                        --domain)
  --http-port N         port of the web app on this machine (default 3000, or a free one)
  --bind ADDR           address the web app listens on (default 127.0.0.1)
  --project NAME        Docker Compose project name (default bragnan, or a free one)

What it installs
  --version V           release to install (default: this installer's release)
  --image-prefix P      registry and owner of the images, e.g. ghcr.io/<owner>
  --server-image IMG    server image without tag (default P/bragnan-server)
  --web-image IMG       web image without tag (default P/bragnan-web)
  --folder FILE         with --engine none: the version's folder from a file on disk (checked
                        against --folder-sha256, or FILE.sha256 beside it)
  --bundle FILE         deployment files from a release tarball on disk (checked against
                        FILE.sha256 or --sha256)
  --sha256 HASH         expected checksum of --bundle
  --release-base URL    where releases are downloaded from (https only)
  --pull always|missing when to pull images (install: missing, update: always)

What is missing on this machine
  --install-deps        install Docker, Compose, age or gVisor when they are missing, without
                        asking (with a terminal the installer asks; without one it only says what
                        to run)
  --engine docker|podman|none  what runs Bragnan. The default is Docker, or Podman when it is
                        here and Docker is not (docs/operations/podman.md). With none, Bragnan runs
                        without containers, as services of this machine: only the sandbox, the
                        browser and the other optional parts use Podman, if you want them
                        (docs/operations/without-containers.md). Chosen on the first install, kept
                        afterwards

The code sandbox (where Bragnan runs the programs it writes)
  --sandbox             turn it on: installs gVisor, which gives each program its own kernel
                        (a first install does it by default; with a terminal it asks)
  --no-gvisor           with --sandbox or machine: standard containers instead of gVisor, which share this
                        server's kernel (weaker; only where gVisor cannot run)
  --no-sandbox          leave it out; a sandbox already on stays on

Models that run on this server (docs/operations/local-models.md)
  --local-models        install the service that runs them (about 300 MB, 4 GB with an NVIDIA
                        card); a first install asks, and the answer is no unless you say yes
  --no-local-models     do not ask
  --delete-models       with component remove models: delete the downloaded models too

Search on the web (docs/operations/web-search.md)
  --search              install SearXNG, a search engine for the assistant that needs no account
                        (about 100 MB of memory); a first install does it by default, and asks
                        when there is a terminal
  --no-search           leave it out

Search in memories and files (docs/operations/local-embeddings.md)
  --memory-search       on a first install, download the model that finds texts by meaning and not
                        only by their words (about 118 MB, from huggingface.co); with a terminal it asks
  --no-memory-search    do not ask: search uses words only until a model is installed in Bragnan

The count of installations (docs/operations/install-count.md)
  --count               once a week and after each update, send a random number and the version to the
                        people who make Bragnan, so that they know how many installations there are and
                        which versions still run; nothing else.
                        A first install does it by default, and asks when there is a terminal
  --no-count            send nothing. Both can be changed in Administration, Updates

Buttons in Bragnan (updates, backups, antivirus…)
  --no-manager          leave out the manager, the small service that runs this script when an
                        administrator clicks; everything is then done with this script by hand.
                        It controls Docker on this machine, which only administrators can ask it
                        to do (docs/operations/manager.md). --manager turns it on again

How much the assistant does without asking (docs/guide/autonomy.md)
  --mode MODE           careful: it asks before every sensitive action (the default)
                        free-for-admins: it acts without asking for the people who run Bragnan
                        free: it acts without asking for everyone
                        with a terminal a first install asks; all of it can be changed later in
                        Administration, Autonomy

Science kits for the workshop (docs/operations/kits.md), none by default
  --kits LIST           install these for everyone once the workshop is on, such as data,maths,r.
                        Kits: data, maths, r, ml, cad, simulation, cfd, chemistry, biology,
                        medicine, maps, finance, optimisation, astronomy, signal, writing
  --no-kits             do not ask

What Bragnan can do for everyone (docs/operations/settings.md)
  --features LIST       on from the start, such as browser,workshop
  --no-features LIST    off from the start, such as wake_phrase
                        Names: internet, browser, workshop, app_builds, thinking, requests_together, wake_phrase,
                        openai_api
                        With a terminal a first install shows them to tick. Changed in
                        Administration, Features

The assistant's browser (docs/operations/sandbox.md, The browser)
  --browser NAME        auto: the one that suits this server's memory (the default)
                        full: a complete Chromium    light: Chromium without a window
                        chrome: Google Chrome        text: Lightpanda, which only reads
                        with a terminal a first install asks. It is downloaded once an administrator
                        turns the browser on, and changed in Administration, Instance
  --helpers-browser NAME  the one of the helpers that work side by side on a big request:
                        text (the default), light, or same as the assistant

The home screen (docs/guide/what-is-bragnan.md)
  --layout NAME         how it is arranged for who has not chosen: presence (the default),
                        presence-thread, presence-wide, classic, workbench or focus.
                        With a terminal a first install asks and shows each. Changed in
                        Administration, Instance; everyone chooses their own in My Bragnan

The first administrator
  --admin-email E       create them at the end of the install (with a terminal the installer
  --admin-name N        asks; without one, these three create them, or a setup link is printed).
                        The first word of the name is their first name, the rest their last name
  --admin-password-file F   the password, on the file's first line (never on the command line)

Backups
  --age-recipient KEY   encrypt backups for this age public key (saved in .env); without one,
                        backups are not encrypted and leave the vault key out
  --identity FILE       age identity that decrypts a backup (restore)
  --keep N              backups to keep before old ones are listed for removal (default 7)
  --keep-days N         and those older than N days (default 0: whatever their age); the last
                        backup always stays
  --keep-gb N           and the oldest ones once all of them take more than N GB (default 0: no limit)
  --save-keep           with backup or update: these limits also apply to the next backups
  --prune               remove backups beyond these limits (never without this flag)
  --no-backup           update or restore without the safety backup first
  --tidy                with restore: once Bragnan runs again, remove the copies it kept aside, when
                        the safety backup holds the same and can be read on this server
  --with-version        with restore: also put back the version of Bragnan that made the backup, whose
                        database a newer version changes for good

Behaviour
  -y, --yes             answer yes to questions; needed when there is no terminal
  --dry-run             say what would change, change nothing
  --progress            for a program that runs this one: also lines that start with "@bragnan"
  -h, --help            this help
EOF
}

# ---------------------------------------------------------------------------------------------
# Arguments

ORIG_ARGS=("$@")
PROGRESS=0
CMD=""
INSTALL_DEPS=0 ENGINE=docker ENGINE_ASKED="" FOLDER_FILE="" FOLDER_SHA="" ADMIN_EMAIL="" ADMIN_NAME="" ADMIN_PASSWORD_FILE=""
DIR="" URL="" DOMAIN="" TLS="" HTTP_PORT="" BIND="" PROJECT="" VERSION=""
IMAGE_PREFIX="" SERVER_IMAGE="" WEB_IMAGE="" BUNDLE="" BUNDLE_SHA="" RELEASE_BASE="" PULL=""
AGE_RECIPIENT="" IDENTITY="" KEEP="" KEEP_DAYS="" KEEP_GB="" SAVE_KEEP=0 PRUNE=0 NO_BACKUP=0 TIDY=0 WITH_VERSION=0 YES=0 DRY=0 RESTORE_FILE=""
SANDBOX=0 SANDBOX_ON=0 NO_GVISOR=0 MANAGER=0 COMPONENT_ACTION="" COMPONENT="" MEMORY_OF="" MEMORY_MB="" MAIN_DOMAIN="" WORK_ACTION="" TERMINAL_ACTION=""
MACHINE_ACTION="" MACHINE_NAME="" MACHINE_ADDRESS="" NEW_CODE=0
WAY_IN="" WAY_PUBLIC=0 WAY_KEY_FILE="" WAY_DOMAIN=""
LOCAL_MODELS=0 SEARCH=0 MEMORY_SEARCH=0 COUNT=0 DELETE_MODELS=0 INSTALL_MODE="" INSTALL_KITS="-" INSTALL_BROWSER="" INSTALL_HELPERS="" INSTALL_LAYOUT="" INSTALL_FEATURES="" INSTALL_NO_FEATURES=""
# The science kits of kits/kits.json, in its order (ADR-0100; a test of the agent checks the list).
KITS="data maths r ml cad simulation cfd chemistry biology medicine maps finance optimisation astronomy signal writing"
# The browsers of contracts/browser-engines.json, and the memory from which the complete one suits a server.
BROWSERS="auto full light chrome text"
# What is on or off for everyone (contracts/features.json; a test of the agent checks the list): its id, how an
# instance starts, what it needs, its marks, its name and what it does.
FEATURES="internet|off|sandbox||Internet access for programs|Programs in the sandbox may reach the sites it allows
browser|off|sandbox||Browser|Bragnan opens, reads and uses web pages
workshop|off|sandbox||Workshop|A space of each person where Bragnan installs software and keeps it
app_builds|off|sandbox||Apps in Rust|Bragnan also builds apps in Rust, which takes a large image
thinking|on|||Choosing how much Bragnan thinks|People may ask for a quick answer or for deeper thinking, message by message
requests_together|on|||Requests that work together|A person's requests tell each other what they find, wait for one another and hand work over, and so do the helpers of a request
wake_phrase|on|||Waking Bragnan by voice|Devices may listen for a phrase, if their owner turns it on
openai_api|off||sensitive|Other programs talk to Bragnan like to a model|An address that speaks like OpenAI, for editors, chat apps and scripts
scim|off||sensitive|Accounts kept by a company directory|Microsoft Entra, Okta or another directory makes the accounts here, closes them and says who is in which group
answer_links|on|||Sharing an answer by link|A link shows a copy of an answer, or of a conversation, to anyone who has it
offline_copies|on|||Opening without a connection|A device keeps the web app and copies of what its person read lately, until they sign out
chats|on|||Chat apps|People talk to Bragnan from WhatsApp, Telegram, Discord and others, and are told things there
public_apps|off||sensitive|Putting an app on the web|The page of an app gets an address anyone can open without an account, with a password if wanted
public_pages|off||sensitive|Putting a page on the web|A page somebody arranged gets an address anyone can open without an account, with a password if wanted
space_threads|on|||Conversations in shared spaces|The members of a shared space write to Bragnan in the same conversation, with what the space shares, and all read the answers
group_spaces|off||sensitive|Shared spaces in groups|A group of a chat app answers the members of a shared space, with its files and tasks; everybody in the group reads it
morning_brief|on|||Morning brief|A summary of the day, at the time each person chooses, for those who turn it on
read_scans|on|||Reading scans and photos|Scanned pages and photos of text are read by a model that sees pictures
kept_folders|on|||Folders kept up to date|The documents of a folder people choose in their drives are kept in their memory, and up to date
memory_reread|on|||Reading the day again|At night, Bragnan reads again what people wrote to it during the day, and remembers what it had missed. Each person sees what was found, takes it back or turns this off
memory_tidy|on|||Tidying the memory|At night, Bragnan proposes to put together memories that say the same, and to forget what no longer holds
contacts|on|||Contacts|Bragnan finds an address or a number in the address books people connect: Google, Outlook, iCloud, a file
bank_accounts|off||sensitive, experimental|Bank accounts|Bragnan reads the balances and payments of the bank accounts people connect, or of a statement file, and answers questions about them. It can never move money
health_data|off||sensitive, experimental|Health data|The phone app sends what the phone says of each day: steps, sleep, heart rate, weight, workouts. The assistant answers questions about them, with models of their own network unless they allow others
drives|on|||Online storage|People connect their Google Drive, OneDrive, Dropbox and others, and Bragnan finds files there
edit_messages|on|||Changing a message|People ask an earlier message again, as it was or in other words, and go from one version of the conversation to the other
thoughts|on|||What Bragnan thinks|While a request works, people see what the model thinks at each step, when its provider gives it; it stays in the details of the answer
self_check|on|||Checking before it answers|Bragnan goes over its answer point by point against what was asked, and corrects it before giving it
fast|on|||Fast mode|A person can choose a fast answer, also for a request that takes long: fewer searches, and less checked
accept_all|on|||Accept everything|In a conversation where the person turns it on, Bragnan stops asking before it acts, but for a few things such as paying
advice|on|||Advice under an answer|When it would help, Bragnan proposes to think longer, to ask other models, to start a deep research, or to let an urgent request go first; the person decides
compare_models|on|||Comparing models|Several models answer the same message side by side, with what each one cost, and the person keeps one answer
office_files|on|||Word, Excel and PowerPoint files|Bragnan writes them in Files, without the sandbox
outside_media|on|||Videos and sounds of other sites|A YouTube, Vimeo, Dailymotion, SoundCloud or Spotify link plays inside the answer, after a click, and on a page
page_embeds|on|||Sites and code on pages|A page shows another site, or runs code that is pasted, in a frame kept apart from the rest
link_previews|on|||Previews of links|A link in an answer shows the title, the picture and the icon of its page, read by the server
import_assistant|on|||Moving in with the help of the assistant|Bragnan looks at what comes from the old assistant, over SSH too, and finishes the work
tables|on|||Tables|Databases people make for what they follow, that Bragnan fills, finds and counts
pages|on|||Pages|Pages people arrange as they like with answers, tables, apps, notes and what their day holds
kept_texts|on|||Texts kept up to date|Texts that the assistant writes again on a page, as often as each person says and under the monthly cap they set
home|on|||Home|People connect the systems of their home, such as Home Assistant or openHAB, see and command its devices, and let others in
weather|on|||Weather|The weather of a city on a page, read at Open-Meteo, which is free for what is not commercial
news|on|||News|What the sites people choose publish, on a page: the server reads their RSS or Atom feeds
currency_rates|on|||Currency rates|Amounts in other currencies on a page, with the reference rates that the European Central Bank publishes each working day
maps|on|||Maps and places|Bragnan looks for real places in OpenStreetMap and shows them on a map whose streets open after a click
tasks_alone|on|||Tasks done alone|The assistant begins by itself the tasks people leave to it, and tells them when they can read the result
automation_care|on|||Automations that improve|The assistant proposes better automations after a few runs, and repairs their programs when they fail
tested_code|on|||Code given with its tests|Code the assistant writes to be kept comes with tests, which it runs before it says that it works
goals|on|||Goals|The assistant keeps at what a person wants to reach, turn after turn, until it is done or they are needed
linked_notes|on|||Linked notes and comments|Notes name each other between double brackets and show which ones name them, and people write comments beside a file
write_together|on|||Writing together|In a shared space, several people write in the same text file at the same time, each seeing what the others type
packs|on|||Packs|Skills, automations, connections and instructions that go together, added at once and taken away at once
mcp_screens|on|||Screens of connected services|A connected service may show its result in a page of its own under the answer, kept apart from the rest
interpreter|on|||Interpreter|Two people who speak two languages talk through one screen, which says aloud in one what was said in the other
live_talk|off||sensitive, experimental|Talking in real time|Bragnan is talked with as on the telephone, through a service that hears and speaks, paid by its use
talk_sight|off||sensitive, experimental|Showing the camera or the screen while talking|During a talk in real time, people show their camera or their screen to the service that talks with them
phone_calls|off||sensitive, experimental|Phone calls|Bragnan calls a number for someone, who approves each call, through the Twilio account of the instance
join_calls|off||sensitive, experimental|Notes of video calls|Bragnan joins a Meet, Zoom, Teams or Jitsi call for someone, says it is an AI, listens and makes the notes
recordings|on|||Notes of recordings|What is said in a meeting, a memo or a video is written down, then summed up
your_browser|off||sensitive|Acting in people's own browsers|With the browser extension, Bragnan reads and uses the sites each person allows, where they are signed in
computers|on|||My computers|Bragnan reads files, changes them and starts programs on the computers people connect, asking them first
ways_out|off|||Ways out|Bragnan reaches the internet from another address: a VPN, a home, a proxy
coding_agents|off||sensitive|Coding agents on people's computers|Bragnan gives work to Claude Code, Codex and others that people installed on their own computer
demonstrations|off||sensitive, experimental|Learning from a demonstration|People show on their screen how they do something, and Bragnan writes a skill from the pictures they keep and from what they said
local_models|off|||Models on this server|Models run on the server itself, without any service on the internet
science_kits|off|||Science kits|Software for calculation, statistics, chemistry, maps and more, ready in the workshop
training|off|||Training|People train small models of their own on a table, or teach one a task
github|off|||GitHub|Bragnan reads code repositories, and proposes changes there
outside_agents|off||sensitive|Agents outside Bragnan|People add agents that run elsewhere and speak A2A, and Bragnan asks them things or gives them work
virtual_cards|off||sensitive|Virtual cards|Bragnan makes a card with a limit for one payment, that the person approves
single_sign_on|off|||Single sign-on|People sign in with the account of their company or school
custom_roles|off|||Roles of your own|Roles besides the six that come with Bragnan, with the rights you choose
your_phone|on|||Asking people's phones|Bragnan asks the phone app for a place, a contact or calendar events, and the person sends it or not
phone_widgets|on|||Phone widgets and watch|Ask Bragnan from the home screen of a phone, and see what waits and the tasks of the day; on an Apple Watch, ask by voice
server_terminal|off||sensitive|Terminal of the server|Administrators open a terminal of the server in the app, with a code from their authenticator app; install.sh terminal on allows it first
security_check|on|||Weekly security check|Once a week, administrators are told of what is new in how the instance is set up and could let somebody in; Health has the checks at any time
second_opinion|on|||A second opinion|Before a weighty action that nobody is asked about, the model checks that it fits what was asked, and asks if not
own_checks|off|||Your own checks|People write a few lines of JavaScript that run before or after an action, and can have Bragnan ask, refuse, or hide part of a result
traps|on|||Traps and secrets|Characters nobody sees are taken out of what is read, and Bragnan asks before a key or a card number leaves
trap_reader|off|||Texts read twice for traps|Before Bragnan uses a page or an email, the model says whether it gives orders to an assistant: one more short request for each"
# Those the helpers of a big request can have, the recommended one first (ADR-0161).
HELPERS_BROWSERS="text light same"
# How the home screen can be arranged (contracts/layouts.json).
# <layouts> written by scripts/layout-art.mjs
LAYOUTS="presence presence-thread presence-wide classic workbench focus"
about_layout() { # its name and what it is
  case "$1" in
    presence) printf '%s' 'Presence: The sphere in the middle, and one answer at a time. Arrows go to the other questions of the topic.' ;;
    presence-thread) printf '%s' 'Presence, as a thread: The sphere at the top. Under it, every question of the topic and its answer, one after the other: scroll up to read the earlier ones.' ;;
    presence-wide) printf '%s' 'Presence, wide: On a wide screen, the sphere, its steps and what it is doing stay on the left. The answer has all the room on the right.' ;;
    classic) printf '%s' 'Classic: Your requests in a column that folds, the conversation as a thread in the middle, the message box under it. No sphere.' ;;
    workbench) printf '%s' 'Workbench: Your requests, then the conversation in short bubbles. On the right, what Bragnan is doing now, and under a line the whole answer.' ;;
    focus) printf '%s' 'Reading: One large answer and nothing else. Your requests are behind a button above the message box.' ;;
  esac
}
draw_layout() {
  case "$1" in
    presence) cat <<'DRAWING'
╭────────────────────────────────────────────────────────────────╮
│                                                                │
│                                                                │
│                              ▄▄▄▄                              │
│                            ▄██████▄                            │
│  ▒▒▒▒▒▒▒▒▒▒▒               ████████                            │
│                            ▀██████▀                            │
│  ▒▒▒▒▒▒▒▒▒▒▒                 ▀▀▀▀                              │
│                        ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓                        │
│  ▒▒▒▒▒▒▒▒▒▒▒                                                   │
│                  ────────────────────────────                  │
│  ▒▒▒▒▒▒▒▒▒▒▒     ────────────────────────────                  │
│                  ────────────────────────────                  │
│  ▒▒▒▒▒▒▒▒▒▒▒     ────────────────────────────                  │
│                  ────────────────────────────                  │
│  ▒▒▒▒▒▒▒▒▒▒▒     ────────────────────────────                  │
│                  ──────────────────                            │
│                  ╔══════════════════════════╗                  │
│                  ║                          ║                  │
│                  ╚══════════════════════════╝                  │
│                                                                │
╰────────────────────────────────────────────────────────────────╯
DRAWING
      ;;
    presence-thread) cat <<'DRAWING'
╭────────────────────────────────────────────────────────────────╮
│                                                                │
│                             ▄████▄                             │
│                             ██████                             │
│                             ▀████▀                             │
│  ▒▒▒▒▒▒▒▒▒▒▒                                                   │
│                               ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓                  │
│  ▒▒▒▒▒▒▒▒▒▒▒     ────────────────────────────                  │
│                  ────────────────────────────                  │
│  ▒▒▒▒▒▒▒▒▒▒▒     ────────────────────────────                  │
│                  ──────────────────                            │
│  ▒▒▒▒▒▒▒▒▒▒▒                     ▓▓▓▓▓▓▓▓▓▓▓▓                  │
│                                                                │
│  ▒▒▒▒▒▒▒▒▒▒▒     ────────────────────────────                  │
│                  ────────────────────────────                  │
│  ▒▒▒▒▒▒▒▒▒▒▒     ────────────────────────────                  │
│                  ──────────────────                            │
│                  ╔══════════════════════════╗                  │
│                  ║                          ║                  │
│                  ╚══════════════════════════╝                  │
│                                                                │
╰────────────────────────────────────────────────────────────────╯
DRAWING
      ;;
    presence-wide) cat <<'DRAWING'
╭────────────────────────────────────────────────────────────────╮
│                                                                │
│                                                                │
│                                      ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓          │
│                ░░░░░░░░░░░░                                    │
│  ▒▒▒▒▒▒▒▒▒▒▒   ░░░░░░░░░░░░  ────────────────────────────────  │
│                ░░░░░░░░░░░░  ────────────────────────────────  │
│  ▒▒▒▒▒▒▒▒▒▒▒   ░░░░░░░░░░░░  ────────────────────────────────  │
│                              ────────────────────────────────  │
│  ▒▒▒▒▒▒▒▒▒▒▒       ▄▄▄       ────────────────────────────────  │
│                  ███████     ────────────────────────────────  │
│  ▒▒▒▒▒▒▒▒▒▒▒     ███████     ────────────────────────────────  │
│                  ███████     ────────────────────────────────  │
│  ▒▒▒▒▒▒▒▒▒▒▒       ▀▀▀       ────────────────────────────────  │
│                              ────────────────────────────────  │
│  ▒▒▒▒▒▒▒▒▒▒▒   • • • • • •   ────────────────────────────────  │
│                              ────────────────────              │
│                              ╔══════════════════════════════╗  │
│                              ║                              ║  │
│                              ╚══════════════════════════════╝  │
│                                                                │
╰────────────────────────────────────────────────────────────────╯
DRAWING
      ;;
    classic) cat <<'DRAWING'
╭────────────────────────────────────────────────────────────────╮
│             ┊                                                  │
│             ┊                                                  │
│             ┊                           ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓        │
│  ▒▒▒▒▒▒▒▒▒▒▒┊                                                  │
│             ┊        ──────────────────────────────────        │
│  ▒▒▒▒▒▒▒▒▒▒▒┊        ──────────────────────────────────        │
│             ┊        ──────────────────────────────────        │
│  ▒▒▒▒▒▒▒▒▒▒▒┊        ─────────────────────                     │
│             ┊                               ▓▓▓▓▓▓▓▓▓▓▓        │
│  ▒▒▒▒▒▒▒▒▒▒▒┊                                                  │
│             ┊        ──────────────────────────────────        │
│  ▒▒▒▒▒▒▒▒▒▒▒┊        ──────────────────────────────────        │
│             ┊        ──────────────────────────────────        │
│  ▒▒▒▒▒▒▒▒▒▒▒┊        ──────────────────────────────────        │
│             ┊        ──────────────────────────────────        │
│  ▒▒▒▒▒▒▒▒▒▒▒┊        ─────────────────────                     │
│             ┊        ╔════════════════════════════════╗        │
│  ▒▒▒▒▒▒▒▒▒▒▒┊        ║                                ║        │
│             ┊        ╚════════════════════════════════╝        │
│             ┊                                                  │
╰────────────────────────────────────────────────────────────────╯
DRAWING
      ;;
    workbench) cat <<'DRAWING'
╭────────────────────────────────────────────────────────────────╮
│             ┊                       ┊                          │
│             ┊                       ┊                          │
│             ┊          ▓▓▓▓▓▓▓▓▓▓▓  ┊   ░░░░░░░░░░░░░░░░░░░    │
│  ▒▒▒▒▒▒▒▒▒▒▒┊                       ┊   ░░░░░░░░░░░░░░░░░░░    │
│             ┊  ───────────────      ┊   ░░░░░░░░░░░░░░░░░░░    │
│  ▒▒▒▒▒▒▒▒▒▒▒┊  ───────────────      ┊   ░░░░░░░░░░░░░░░░░░░    │
│             ┊  ──────────           ┊   ░░░░░░░░░░░░░░░░░░░    │
│  ▒▒▒▒▒▒▒▒▒▒▒┊                       ┊   ░░░░░░░░░░░░░░░░░░░    │
│             ┊            ▓▓▓▓▓▓▓▓▓  ┊                          │
│  ▒▒▒▒▒▒▒▒▒▒▒┊                       ┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈┈│
│             ┊  ───────────────      ┊                          │
│  ▒▒▒▒▒▒▒▒▒▒▒┊  ───────────────      ┊  ──────────────────────  │
│             ┊  ──────────           ┊  ──────────────────────  │
│  ▒▒▒▒▒▒▒▒▒▒▒┊                       ┊  ──────────────────────  │
│             ┊                       ┊  ──────────────────────  │
│  ▒▒▒▒▒▒▒▒▒▒▒┊                       ┊  ──────────────────────  │
│             ┊  ╔═════════════════╗  ┊  ──────────────────────  │
│  ▒▒▒▒▒▒▒▒▒▒▒┊  ║                 ║  ┊  ──────────────────────  │
│             ┊  ╚═════════════════╝  ┊  ──────────────          │
│             ┊                       ┊                          │
╰────────────────────────────────────────────────────────────────╯
DRAWING
      ;;
    focus) cat <<'DRAWING'
╭────────────────────────────────────────────────────────────────╮
│                                                                │
│                                                                │
│                        ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓                        │
│                                                                │
│         ──────────────────────────────────────────────         │
│         ──────────────────────────────────────────────         │
│         ──────────────────────────────────────────────         │
│         ──────────────────────────────────────────────         │
│         ──────────────────────────────────────────────         │
│         ──────────────────────────────────────────────         │
│         ──────────────────────────────────────────────         │
│         ──────────────────────────────────────────────         │
│         ──────────────────────────────────────────────         │
│         ────────────────────────────                           │
│                           • • • • •                            │
│                                                                │
│         ╔════════════════════════════════════════════╗         │
│         ║                                            ║         │
│         ╚════════════════════════════════════════════╝         │
│                                                                │
╰────────────────────────────────────────────────────────────────╯
DRAWING
      ;;
  esac
}
# </layouts>
BROWSER_FULL_FROM_MB=6000

need_value() { [ $# -ge 2 ] && [ -n "$2" ] || die "$1 needs a value"; }
while [ $# -gt 0 ]; do
  case "$1" in
    check | install | update | restart | backup | status | setup-link | uninstall | host | help)
      [ -z "$CMD" ] || die "one command at a time"
      CMD="$1"
      ;;
    restore)
      [ -z "$CMD" ] || die "one command at a time"
      CMD=restore
      need_value restore "${2:-}"
      RESTORE_FILE="$2"
      shift
      ;;
    component)
      [ -z "$CMD" ] || die "one command at a time"
      CMD=component
      COMPONENT_ACTION="${2:-}" COMPONENT="${3:-}"
      case "$COMPONENT_ACTION" in add | remove) ;; *) die "component add NAME, or component remove NAME" ;; esac
      case "$COMPONENT" in antivirus | voice | models | sandbox | relaynest | search | signal | tunnels) ;; *) die "the components are: antivirus, voice, models, sandbox, relaynest, search, signal, tunnels" ;; esac
      shift 2
      ;;
    work)
      [ -z "$CMD" ] || die "one command at a time"
      CMD=work
      WORK_ACTION="${2:-}"
      case "$WORK_ACTION" in pause | resume) ;; *) die "work pause, or work resume" ;; esac
      shift
      ;;
    terminal)
      [ -z "$CMD" ] || die "one command at a time"
      CMD=terminal
      TERMINAL_ACTION="${2:-}"
      case "$TERMINAL_ACTION" in on | off) ;; *) die "terminal on, or terminal off" ;; esac
      shift
      ;;
    machine)
      [ -z "$CMD" ] || die "one command at a time"
      CMD=machine
      case "${2:-}" in remove) MACHINE_ACTION=remove; shift ;; "" | -*) ;; *) die "machine, or machine remove" ;; esac
      ;;
    memory)
      [ -z "$CMD" ] || die "one command at a time"
      CMD=memory
      MEMORY_OF="${2:-}" MEMORY_MB="${3:-}"
      [ -n "$MEMORY_OF" ] && [ -n "$MEMORY_MB" ] || die "memory NAME MB, or memory NAME default"
      shift 2
      ;;
    main-domain)
      [ -z "$CMD" ] || die "one command at a time"
      CMD=main-domain
      need_value main-domain "${2:-}"
      MAIN_DOMAIN="$2"
      shift
      ;;
    way-in)
      [ -z "$CMD" ] || die "one command at a time"
      CMD=way-in
      case "${2:-}" in "" | -*) ;; *) WAY_IN="$2"; shift ;; esac
      ;;
    --way-in) need_value "$@"; WAY_IN="$2"; shift ;;
    --public) WAY_PUBLIC=1 ;;
    --key-file) need_value "$@"; WAY_KEY_FILE="$2"; shift ;;
    --dir) need_value "$@"; DIR="$2"; shift ;;
    --engine)
      need_value "$@"
      case "$2" in docker | podman | none) ENGINE_ASKED="$2" ;; *) die "--engine is docker, podman or none" ;; esac
      shift ;;
    --folder) need_value "$@"; FOLDER_FILE="$2"; shift ;;
    --folder-sha256) need_value "$@"; FOLDER_SHA="$2"; shift ;;
    --url) need_value "$@"; URL="$2"; shift ;;
    --domain) need_value "$@"; DOMAIN="$2"; shift ;;
    --tls) need_value "$@"; TLS="$2"; shift ;;
    --http-port) need_value "$@"; HTTP_PORT="$2"; shift ;;
    --bind) need_value "$@"; BIND="$2"; shift ;;
    --project) need_value "$@"; PROJECT="$2"; shift ;;
    --version) need_value "$@"; VERSION="$2"; shift ;;
    --image-prefix) need_value "$@"; IMAGE_PREFIX="$2"; shift ;;
    --server-image) need_value "$@"; SERVER_IMAGE="$2"; shift ;;
    --web-image) need_value "$@"; WEB_IMAGE="$2"; shift ;;
    --bundle) need_value "$@"; BUNDLE="$2"; shift ;;
    --sha256) need_value "$@"; BUNDLE_SHA="$2"; shift ;;
    --release-base) need_value "$@"; RELEASE_BASE="$2"; shift ;;
    --pull) need_value "$@"; PULL="$2"; shift ;;
    --age-recipient) need_value "$@"; AGE_RECIPIENT="$2"; shift ;;
    --identity) need_value "$@"; IDENTITY="$2"; shift ;;
    --keep) need_value "$@"; KEEP="$2"; shift ;;
    --keep-days) need_value "$@"; KEEP_DAYS="$2"; shift ;;
    --keep-gb) need_value "$@"; KEEP_GB="$2"; shift ;;
    --save-keep) SAVE_KEEP=1 ;;
    --prune) PRUNE=1 ;;
    --install-deps) INSTALL_DEPS=1 ;;
    --sandbox) SANDBOX=1 ;;
    --no-sandbox) SANDBOX=-1 ;;
    --no-gvisor) NO_GVISOR=1 ;;
    --name) need_value "$@"; MACHINE_NAME="$2"; shift ;;
    --address) need_value "$@"; MACHINE_ADDRESS="$2"; shift ;;
    --new-code) NEW_CODE=1 ;;
    --local-models) LOCAL_MODELS=1 ;;
    --no-local-models) LOCAL_MODELS=-1 ;;
    --search) SEARCH=1 ;;
    --no-search) SEARCH=-1 ;;
    --memory-search) MEMORY_SEARCH=1 ;;
    --no-memory-search) MEMORY_SEARCH=-1 ;;
    --count) COUNT=1 ;;
    --no-count) COUNT=-1 ;;
    --delete-models) DELETE_MODELS=1 ;;
    --mode) need_value "$@"; INSTALL_MODE="${2//-/_}"; shift ;;
    --kits) need_value "$@"; INSTALL_KITS="${2//,/ }"; shift ;;
    --no-kits) INSTALL_KITS="" ;;
    --features) need_value "$@"; INSTALL_FEATURES="${2//,/ }"; shift ;;
    --no-features) need_value "$@"; INSTALL_NO_FEATURES="${2//,/ }"; shift ;;
    --browser) need_value "$@"; INSTALL_BROWSER="$2"; shift ;;
    --helpers-browser) need_value "$@"; INSTALL_HELPERS="$2"; shift ;;
    --layout) need_value "$@"; INSTALL_LAYOUT="$2"; shift ;;
    --manager) MANAGER=1 ;;
    --no-manager) MANAGER=-1 ;;
    --admin-email) need_value "$@"; ADMIN_EMAIL="$2"; shift ;;
    --admin-name) need_value "$@"; ADMIN_NAME="$2"; shift ;;
    --admin-password-file) need_value "$@"; ADMIN_PASSWORD_FILE="$2"; shift ;;
    --no-backup) NO_BACKUP=1 ;;
    --tidy) TIDY=1 ;;
    --with-version) WITH_VERSION=1 ;;
    -y | --yes) YES=1 ;;
    --dry-run) DRY=1 ;;
    --progress) PROGRESS=1 ;;
    -h | --help) CMD=help ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
  shift
done
CMD="${CMD:-install}"
[ "$CMD" = help ] && { usage; exit 0; }

case "$TLS" in "" | caddy | none) ;; *) die "--tls is caddy or none" ;; esac
[ "$NO_GVISOR" = 0 ] || [ "$SANDBOX" = 1 ] || [ "$COMPONENT" = sandbox ] || [ "$CMD" = machine ] || die "--no-gvisor goes with --sandbox"
[ "$CMD$MACHINE_ACTION" = machine ] || [ "$MACHINE_ADDRESS$NEW_CODE" = 0 ] || die "--address and --new-code go with machine"
[ "$CMD$MACHINE_ACTION" = machine ] || [ "$WAY_IN" = tailscale ] || [ -z "$MACHINE_NAME" ] ||
  die "--name goes with machine, or with way-in tailscale"
case "$CMD $WAY_IN" in
  "install " | "way-in " | "install tailscale" | "install cloudflare" | "way-in tailscale" | "way-in cloudflare" | "way-in off") ;;
  "way-in "* | "install "*) die "the ways in are: tailscale, cloudflare$([ "$CMD" = install ] || echo ", or off")" ;;
  *) [ -z "$WAY_IN" ] || die "--way-in goes with install; on an install that runs: install.sh way-in $WAY_IN" ;;
esac
[ "$WAY_PUBLIC" = 0 ] || [ "$WAY_IN" = tailscale ] || die "--public goes with way-in tailscale"
[ -z "$WAY_KEY_FILE" ] || case "$WAY_IN" in tailscale | cloudflare) ;; *) die "--key-file goes with way-in tailscale or way-in cloudflare" ;; esac
[ -z "$WAY_IN" ] || [ -z "$TLS$URL" ] || die "--way-in gives the address and its certificate: leave out --tls and --url"
if [ "$WAY_IN" = cloudflare ]; then
  # Its domain is the tunnel's: not one for Caddy's certificate.
  WAY_DOMAIN="${DOMAIN,,}"
  DOMAIN=""
elif [ -n "$WAY_IN" ] && [ -n "$DOMAIN" ]; then
  die "--domain goes with way-in cloudflare: Tailscale gives the address by itself"
fi
[ "$CMD" != host ] || [ "$SANDBOX" = 1 ] || die "host prepares this server for the code sandbox: install.sh host --sandbox"
[ "$DELETE_MODELS" = 0 ] || [ "$COMPONENT_ACTION $COMPONENT" = "remove models" ] ||
  die "--delete-models goes with component remove models"
case "$INSTALL_MODE" in "" | careful | free_for_admins | free) ;; *) die "--mode is careful, free-for-admins or free" ;; esac
if [ "$INSTALL_KITS" != - ]; then
  for kit in $INSTALL_KITS; do
    [[ " $KITS " == *" $kit "* ]] || die "--kits takes names among: ${KITS// /, }"
  done
fi
for feature in $INSTALL_FEATURES $INSTALL_NO_FEATURES; do
  grep -q "^$feature|" <<<"$FEATURES" ||
    die "--features and --no-features take names among: $(cut -d"|" -f1 <<<"$FEATURES" | paste -sd, | sed "s/,/, /g")"
done
[ -z "$INSTALL_BROWSER" ] || [[ " $BROWSERS " == *" $INSTALL_BROWSER "* ]] ||
  die "--browser takes one of: ${BROWSERS// /, }"
[ -z "$INSTALL_HELPERS" ] || [[ " $HELPERS_BROWSERS " == *" $INSTALL_HELPERS "* ]] ||
  die "--helpers-browser takes one of: ${HELPERS_BROWSERS// /, }"
[ -z "$INSTALL_LAYOUT" ] || [[ " $LAYOUTS " == *" $INSTALL_LAYOUT "* ]] ||
  die "--layout takes one of: ${LAYOUTS// /, }"
case "$PULL" in "" | always | missing) ;; *) die "--pull is always or missing" ;; esac
[ -z "$HTTP_PORT" ] || [[ "$HTTP_PORT" =~ ^[0-9]+$ && "$HTTP_PORT" -ge 1 && "$HTTP_PORT" -le 65535 ]] ||
  die "--http-port is a port number"
[ -z "$KEEP" ] || [[ "$KEEP" =~ ^[0-9]+$ && "$KEEP" -ge 1 ]] || die "--keep is a number of backups"
[ -z "$KEEP_DAYS" ] || [[ "$KEEP_DAYS" =~ ^[0-9]+$ ]] || die "--keep-days is a number of days (0: whatever their age)"
[ -z "$KEEP_GB" ] || [[ "$KEEP_GB" =~ ^[0-9]+$ ]] || die "--keep-gb is a number of gigabytes (0: no limit)"
[ -z "$PROJECT" ] || [[ "$PROJECT" =~ ^[a-z0-9][a-z0-9_-]*$ ]] ||
  die "--project: lowercase letters, digits, dashes and underscores"
[ -z "$DOMAIN" ] || [[ "$DOMAIN" =~ ^[A-Za-z0-9.-]+$ ]] || die "--domain is a host name"
[ -z "$URL" ] || [[ "$URL" =~ ^https?://[^/[:space:]]+$ ]] ||
  die "--url is scheme and host, like https://bragnan.example.org (no path)"
if [ -n "$DOMAIN" ]; then
  [ "$TLS" != none ] || die "--domain asks Caddy for a certificate; it does not go with --tls none"
  TLS=caddy
fi

# Questions are read from the terminal, also when standard input is not one.
can_ask() { [ "$YES" = 0 ] && (exec </dev/tty) 2>/dev/null; }
ask() { # question default -> REPLY
  local q="$1" d="${2:-}"
  if [ -n "$d" ]; then printf '%s [%s]: ' "$q" "$d" >/dev/tty; else printf '%s: ' "$q" >/dev/tty; fi
  IFS= read -r REPLY </dev/tty || REPLY=""
  REPLY="${REPLY:-$d}"
}
confirm() { # question; yes with --yes, no without a terminal
  [ "$YES" = 1 ] && return 0
  can_ask || return 1
  local a
  printf '%s [y/N]: ' "$1" >/dev/tty
  IFS= read -r a </dev/tty || a=""
  case "$a" in y | Y | yes | YES) return 0 ;; esac
  return 1
}

confirm_yes() { # question; yes by default (Enter), yes with --yes, no without a terminal
  [ "$YES" = 1 ] && return 0
  can_ask || return 1
  local a
  printf '%s [Y/n]: ' "$1" >/dev/tty
  IFS= read -r a </dev/tty || a=""
  case "$a" in "" | y | Y | yes | YES) return 0 ;; esac
  return 1
}

run() { # a command that changes something
  if [ "$DRY" = 1 ]; then
    printf '  %swould run:%s %s\n' "$D" "$N" "$*"
  else
    "$@"
  fi
}

# ---------------------------------------------------------------------------------------------
# Paths and settings

SCRIPT_PATH="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/$(basename "${BASH_SOURCE[0]}")"
SCRIPT_DIR="$(dirname "$SCRIPT_PATH")"

if [ -z "$DIR" ] && [ "$CMD" = machine ]; then
  # Beside a Bragnan of this server, when it has one, and never in it.
  if [ -f "$SCRIPT_DIR/.machine" ]; then
    DIR="$SCRIPT_DIR"
  elif [ "$(id -u)" = 0 ]; then
    DIR=/opt/bragnan-machine
  else
    DIR="$HOME/bragnan-machine"
  fi
elif [ -z "$DIR" ]; then
  if [ -f "$SCRIPT_DIR/.env" ] && [ -f "$SCRIPT_DIR/compose.yml" ]; then
    DIR="$SCRIPT_DIR"
  elif [ "$(id -u)" = 0 ]; then
    DIR=/opt/bragnan
  else
    DIR="$HOME/bragnan"
  fi
fi
case "$DIR" in /*) ;; *) DIR="$PWD/$DIR" ;; esac
DIR="${DIR%/}"
ENV_FILE="$DIR/.env"
[ "$CMD" != machine ] || ENV_FILE="$DIR/.machine"
TMP=""
BACKING_UP=0
LAST_BACKUP=""
QUIET=0
# shellcheck disable=SC2329 # called by the trap
cleanup() {
  # A backup that stopped halfway is recorded too: Health tells the administrators.
  if [ "$BACKING_UP" = 1 ]; then
    BACKING_UP=0
    record_backup false 0 false
  fi
  quiet_over
  tty_back
  [ -z "$TMP" ] || rm -rf "$TMP"
  # The copy that a piped run downloaded (see the top): it has been placed in the install by now.
  if [ -n "${BRAGNAN_INSTALLER_REEXEC:-}" ] && [ "$(dirname "$SCRIPT_DIR")" = "$(dirname "$(mktemp -u)")" ]; then
    rm -rf "$SCRIPT_DIR"
  fi
}
trap cleanup EXIT
tmpdir() { [ -n "$TMP" ] || TMP="$(mktemp -d)"; }

env_get() { # key -> value from .env (empty when unset)
  [ -f "$ENV_FILE" ] || return 0
  grep -E "^$1=" "$ENV_FILE" 2>/dev/null | tail -n 1 | cut -d= -f2- || true
}
env_put() { # key value: set it in .env, keeping every other line
  local k="$1" v="$2" t
  [ "$(env_get "$k")" = "$v" ] && grep -qE "^$k=" "$ENV_FILE" 2>/dev/null && return 0
  if [ "$DRY" = 1 ]; then
    case "$k" in
      *PASSWORD* | *_SECRET) printf '  %swould set:%s %s=<random>\n' "$D" "$N" "$k" ;;
      *) printf '  %swould set:%s %s=%s\n' "$D" "$N" "$k" "$v" ;;
    esac
    return 0
  fi
  t="$(mktemp "$DIR/.env.XXXXXX")"
  K="$k" V="$v" awk 'BEGIN { k = ENVIRON["K"]; v = ENVIRON["V"]; done = 0 }
    index($0, k "=") == 1 { if (!done) print k "=" v; done = 1; next }
    { print }
    END { if (!done) print k "=" v }' "$ENV_FILE" >"$t"
  chmod 600 "$t"
  mv "$t" "$ENV_FILE"
}
env_default() { [ -n "$(env_get "$1")" ] || env_put "$1" "$2"; }
random_hex() { od -An -tx1 -N24 /dev/urandom | tr -d ' \n'; }

# docker compose in the install directory, with its .env only: variables of the calling shell
# with the same names would otherwise win over it.
dc() {
  local -a clear=()
  local v
  while IFS= read -r v; do clear+=(-u "$v"); done < <(compgen -e | grep -E '^(BRAGNAN_|COMPOSE_|POSTGRES_|BACKUP_)' || true)
  if without_containers; then
    # The version's own program answers for its services, and hands the others to Compose.
    (cd "$DIR" && env "${clear[@]}" "$(version_folder)/usr/local/bin/bragnan-native" native --dir "$DIR" "$@")
    return
  fi
  (cd "$DIR" && env "${clear[@]}" docker compose "$@")
}
project() { env_get COMPOSE_PROJECT_NAME; }
installed() { [ -f "$ENV_FILE" ] && [ -f "$DIR/compose.yml" ]; }
need_installed() { installed || die "no Bragnan install in $DIR (use --dir)"; }
running() { installed && [ -n "$(dc ps -q 2>/dev/null)" ]; }
volume() { # compose volume name -> docker volume, or its folder without containers
  if without_containers; then
    [ ! -d "$DIR/data/$1" ] || printf '%s' "$DIR/data/$1"
    return 0
  fi
  docker volume ls -q --filter "label=com.docker.compose.project=$(project)" \
    --filter "label=com.docker.compose.volume=$1" | head -n 1
}
# A copy of a volume beside it, for a restore that has to be undone.
volume_beside() { # volume, copy
  if without_containers; then mkdir -m 700 "$2"; else docker volume create --label "bragnan.restore-of=$1" "$2" >/dev/null; fi
}
volume_gone() { # volume
  if without_containers; then
    case "$1" in "$DIR"/data/*-before-restore-*) rm -rf "$1" ;; *) return 1 ;; esac
  else docker volume rm "$1" >/dev/null; fi
}
volume_rm_words() { if without_containers; then echo "rm -rf"; else echo "$(engine_command) volume rm"; fi; }
# How to read what the services say, and how to run something in one.
logs_words() { if without_containers; then echo "journalctl -u '$(project)-*'"; else echo "$(compose_words) logs"; fi; }
compose_words() {
  if without_containers; then echo "$(version_folder)/usr/local/bin/bragnan-native native --dir $DIR"
  else echo "cd $DIR && $ENGINE compose"; fi
}
pg_image() { full_image "$(grep -m 1 -E 'pgvector|postgres' <<<"$(dc config --images 2>/dev/null)" || true)"; }
# Small jobs on volumes and on files owned by the server's user run in a throwaway container of
# the database image (already on this machine): no network, removed at once.
helper() {
  if without_containers; then dc run "$@"; else docker run --rm --network none --user 0 "$@"; fi
}

# ---------------------------------------------------------------------------------------------
# What is missing on this machine: checked first, then offered, never installed behind one's back

as_root() { # a command, as root: directly, or through sudo
  if [ "$(id -u)" = 0 ]; then
    "$@"
  elif have sudo; then
    sudo "$@"
  else
    return 1
  fi
}

may_install() { # what: yes when --install-deps, or when the person says yes
  [ "$INSTALL_DEPS" = 1 ] && return 0
  [ "$YES" = 1 ] && return 1
  confirm_yes "$1"
}

pkg_install() { # packages…: with the system's package manager
  if have apt-get; then
    as_root env DEBIAN_FRONTEND=noninteractive apt-get update -qq && as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "$@"
  elif have dnf; then as_root dnf install -y -q "$@"
  elif have yum; then as_root yum install -y -q "$@"
  elif have zypper; then as_root zypper --non-interactive install "$@"
  elif have apk; then as_root apk add --no-cache "$@"
  elif have pacman; then as_root pacman -S --noconfirm "$@"
  else return 1; fi
}

# Runs this installer again as root, with the same arguments (Docker needs root, or its group).
again_as_root() { # why
  if [ "$(id -u)" != 0 ] && have sudo && [ "$DRY" = 0 ] && confirm_yes "$1 Continue as root with sudo?"; then
    info "running the installer again with sudo (the install goes to /opt/bragnan unless --dir says otherwise)"
    exec sudo bash "$SCRIPT_PATH" "${ORIG_ARGS[@]}"
  fi
  return 1
}

# ── The engine: Docker, or Podman (docs/operations/podman.md, ADR-0261) ──
#
# Podman answers Docker's own requests at its socket, so the same compose.yml and the same images run on both.
# It is the system's Podman, run by root: gVisor cannot limit the memory of a program under one without root.

# Compose, which Podman runs as a separate program. The checksums are those of its release.
COMPOSE_VERSION=v5.8.1
COMPOSE_SHA_x86_64=cf2713394ca63900da5d00e0be12045634cea93a504e1ab2f2ae24eed7f2d359
COMPOSE_SHA_aarch64=e169103deb35aa6633a78eca0a2a0658275d573dd689a33c839c71badfa00cce
COMPOSE_PLUGIN=/usr/local/lib/docker/cli-plugins/docker-compose
MIN_PODMAN="4.9.0"
# A dry run that said it would install Compose does not then stop for want of it.
COMPOSE_COMES=0
# Podman starts a container that fails again at once, without end: more than two times a second, measured. After this
# many it stays off; starting it by hand, a restart of Bragnan or of the machine begins again.
PODMAN_RESTART="on-failure:50"
PODMAN_SOCKET=/run/podman/podman.sock
# Podman ignores the runtime a container asks for: the programs of the assistant have a service of their own, whose
# containers all run under gVisor.
SANDBOX_ENGINE_UNIT=bragnan-sandbox-engine
SANDBOX_ENGINE_SOCKET=/run/bragnan/sandbox-engine.sock

on_podman() { [ "$ENGINE" != docker ]; } # without containers, those of the optional parts
engine_command() { if on_podman; then echo podman; else echo docker; fi; }
engine_name() { if on_podman; then echo Podman; else echo Docker; fi; }
# In the manager's container: Docker's command there speaks to Podman's socket, and nothing of the machine is in reach.
from_the_manager() { ! have podman && have docker; }
without_containers() { [ "$ENGINE" = none ]; }
# Whether a part that needs a container can be had here.
NO_PODMAN="" # why the one that is here cannot be used
containers_here() { ! without_containers || { have podman && [ -z "$NO_PODMAN" ]; }; }
docker_is_podman() { grep -qi podman <<<"$(docker --version 2>/dev/null || true)"; }

choose_engine() {
  local kept
  kept="$(env_get BRAGNAN_ENGINE)"
  if installed && [ -z "$kept" ]; then kept=docker; fi
  if [ -n "$ENGINE_ASKED" ] && [ -n "$kept" ] && [ "$ENGINE_ASKED" != "$kept" ]; then
    case "$kept" in
      none) die "this Bragnan runs without containers, and its data is in $DIR/data: back it up, then restore it in another folder (--dir) with --engine $ENGINE_ASKED" ;;
      *) die "this Bragnan runs on $kept, and its data is in the volumes of $kept: back it up, then restore it in another folder (--dir) with --engine $ENGINE_ASKED" ;;
    esac
  fi
  ENGINE="${ENGINE_ASKED:-$kept}"
  if [ -z "$ENGINE" ]; then
    if { ! have docker || docker_is_podman; } && have podman; then ENGINE=podman; else ENGINE=docker; fi
  fi
  # Another machine for the assistant's programs is a container and nothing else.
  if without_containers && [ "$CMD" = machine ]; then ENGINE=podman; fi
  if on_podman; then podman_as_docker; fi
  if without_containers; then server_account; fi
}

# From here on, `docker` is Podman's command, for this script and what it starts.
podman_as_docker() {
  from_the_manager && ! without_containers && return 0
  tmpdir
  mkdir -p "$TMP/engine"
  if without_containers && ! have podman; then
    # Nothing has to be there: no container, no image, no volume.
    cat >"$TMP/engine/docker" <<'EOF'
#!/bin/sh
case "$1" in ps | volume | image | images | network | info | inspect | stats) exit 0 ;; esac
echo "this part runs in a container, which needs Podman" >&2
exit 127
EOF
    chmod 755 "$TMP" "$TMP/engine" "$TMP/engine/docker"
    PATH="$TMP/engine:$PATH"
    export PATH
    return 0
  fi
  # Podman says that Compose is another program before each answer of it. 4.9 only listens to its configuration: the line
  # it writes then ends with a colour, stuck to the first word of Compose.
  printf '[engine]\ncompose_warning_logs = false\n' >"$TMP/engine/containers.conf"
  cat >"$TMP/engine/docker" <<'EOF'
#!/bin/sh
export PODMAN_COMPOSE_WARNING_LOGS=false
export CONTAINERS_CONF_OVERRIDE="${CONTAINERS_CONF_OVERRIDE:-${0%/*}/containers.conf}"
exec podman "$@"
EOF
  chmod 755 "$TMP" "$TMP/engine" "$TMP/engine/docker"
  PATH="$TMP/engine:$PATH"
  export PATH
}

# Podman looks for an image without a registry nowhere by itself; Docker, on its own.
full_image() { # name
  if ! on_podman; then printf '%s' "$1"; return 0; fi
  case "$1" in
    *.*/* | *:*/* | localhost/* | "") printf '%s' "$1" ;;
    */*) printf 'docker.io/%s' "$1" ;;
    *) printf 'docker.io/library/%s' "$1" ;;
  esac
}

# ── Without containers (docs/operations/without-containers.md, ADR-0262) ──
#
# A version is one folder with everything it needs, PostgreSQL and its libraries included. The program in it that
# answers for Compose (bragnan-native) writes the services of compose.yml as units of systemd.

MIN_SYSTEMD=247
version_folder() { printf '%s' "$DIR/versions/${1:-$(env_get BRAGNAN_VERSION)}"; }
# The number of the account the server runs as: 10001 as in the containers, unless it was taken here.
server_account() {
  local n
  n="$(id -u bragnan 2>/dev/null || true)"
  MASTER_KEY_UID="${n:-$MASTER_KEY_UID}"
}

ensure_native() {
  if [ "$(id -u)" != 0 ] && [ "$DRY" = 0 ]; then
    again_as_root "Without containers, Bragnan is made of services of this machine, which only root can add." ||
      fail "with --engine none, run this installer as root"
    return 0
  fi
  local v tool
  [ -d /run/systemd/system ] || { fail "without containers, Bragnan needs systemd, which runs its services"; return 0; }
  v="$(systemctl --version 2>/dev/null | awk 'NR == 1 { print $2 }')"
  if [ "${v%%[!0-9]*}" -lt "$MIN_SYSTEMD" ] 2>/dev/null; then
    fail "systemd $v is too old: $MIN_SYSTEMD or newer is needed (Debian 11, Ubuntu 22.04, or newer)"
    return 0
  fi
  case "$(uname -m)" in
    x86_64 | amd64 | aarch64 | arm64) ;;
    *) fail "there is no version of Bragnan without containers for $(uname -m)" ;;
  esac
  for tool in curl tar gzip nsenter useradd getent; do have "$tool" || fail "$tool is missing on this machine"; done
  # Only the optional parts need it, and Bragnan runs without them.
  if ! have podman && [ "$DRY" = 0 ] && [ "$PROBLEMS" = 0 ]; then
    if may_install "The code sandbox, the browser, the voice and the search run in containers, with Podman. Install it now, with this system's package manager?"; then
      podman_packages || warn "Podman could not be installed: the parts that need it stay off"
    else
      info "without Podman, the code sandbox and the browser stay off; install.sh component add sandbox turns them on later"
    fi
  fi
  if have podman; then
    local problems="$PROBLEMS" wrong="$WRONG"
    ensure_podman
    podman_as_docker
    if [ "$PROBLEMS" -gt "$problems" ]; then
      NO_PODMAN="${WRONG#"$wrong"}"
      PROBLEMS="$problems" WRONG="$wrong"
      warn "Bragnan itself does not need Podman: only the parts that run in containers stay off"
    fi
  fi
}

# Downloads a version's folder, checks it and puts it beside the one that runs, which does not notice.
get_folder() { # version
  local v="$1" name base want file part
  # The one that runs is not replaced under itself. Another one is, unless it is what was asked for.
  if [ -e "$(version_folder "$v")/.complete" ]; then
    if [ "$v" = "$(env_get BRAGNAN_VERSION)" ] || [ -z "$FOLDER_SHA" ] ||
      [ "$(cat "$(version_folder "$v")/.complete")" = "$FOLDER_SHA" ]; then return 0; fi
  fi
  case "$(uname -m)" in x86_64 | amd64) name=x86_64 ;; *) name=aarch64 ;; esac
  name="bragnan-native-$v-linux-$name.tar.gz"
  if [ "$DRY" = 1 ]; then
    info "would download $name (about 400 MB) into $DIR/versions"
    return 0
  fi
  step "Downloading $v"
  mkdir -p "$DIR/versions"
  chmod 755 "$DIR/versions"
  part="$(mktemp -d "$DIR/versions/.part-XXXXXX")"
  file="$FOLDER_FILE"
  want="$FOLDER_SHA"
  if [ -n "$file" ]; then
    [ -f "$file" ] || die "no such file: $file"
    if [ -z "$want" ] && [ -f "$file.sha256" ]; then want="$(cut -d' ' -f1 <"$file.sha256")"; fi
  else
    base="${RELEASE_BASE:-$RELEASE_BASE_DEFAULT}"
    if placeholder "$base" || [ "$v" = latest ]; then
      rm -rf "$part"
      die "which version? Without containers, give --version X.Y.Z, or --folder FILE"
    fi
    file="$part/$name"
    # Not in /tmp, which is in memory on many machines.
    fetch "$base/v$v/$name" "$file"
    if [ -z "$want" ]; then
      fetch "$base/v$v/$name.sha256" "$part/sum"
      want="$(cut -d' ' -f1 <"$part/sum")"
    fi
  fi
  [ -n "$want" ] || { rm -rf "$part"; die "no checksum for $(basename "$file"): give --folder-sha256, or put $(basename "$file").sha256 beside it"; }
  if [ "$(sha_of "$file")" != "$want" ]; then
    rm -rf "$part"
    die "$(basename "$file") does not match its checksum: nothing was changed"
  fi
  mkdir "$part/root"
  tar -xzf "$file" -C "$part/root" --numeric-owner || { rm -rf "$part"; die "$(basename "$file") could not be unpacked: is the disk full?"; }
  [ -x "$part/root/usr/local/bin/bragnan-native" ] || { rm -rf "$part"; die "$(basename "$file") is not a version of Bragnan"; }
  chmod 755 "$part/root"
  printf '%s\n' "$want" >"$part/root/.complete"
  rm -rf "$(version_folder "$v")"
  mv "$part/root" "$(version_folder "$v")"
  rm -rf "$part"
  ok "$v is here ($(du -sh "$(version_folder "$v")" | cut -f1))"
}
# The folders of the other versions, once this one runs: earlier ones, or one that did not start.
tidy_folders() {
  local f gone=0
  for f in "$DIR"/versions/* "$DIR"/versions/.part-*; do
    [ -d "$f" ] && [ "$f" != "$(version_folder)" ] || continue
    rm -rf "$f"
    gone=$((gone + 1))
  done
  [ "$gone" = 0 ] || info "$gone other version(s) removed from the disk"
}
# What stands in the way of the services' own addresses: something that listens on all of the machine's.
native_ports() {
  local port what
  for port in 5432 8080 8097; do
    what="$(awk -v p="$(printf '%04X' "$port")" 'FNR > 1 && $4 == "0A" { n = split($2, a, ":"); if (a[n] == p && a[1] ~ /^0+$/) f = 1 } END { if (f) print "yes" }' \
      /proc/net/tcp /proc/net/tcp6 2>/dev/null || true)"
    [ -z "$what" ] || fail "a program of this machine listens on every address at port $port, which Bragnan needs on one of its own (127.83.…): give that program an address, 127.0.0.1 for instance"
  done
}

compose_of_podman() {
  local cv arch sum
  cv="$(docker compose version --short 2>/dev/null | sed 's/^v//' || true)"
  if [ -n "$cv" ] && version_ge "$cv" "$MIN_COMPOSE"; then return 0; fi
  [ "$DRY" = 1 ] && { info "would install Compose $COMPOSE_VERSION in $COMPOSE_PLUGIN"; COMPOSE_COMES=1; return 0; }
  may_install "Podman needs Docker Compose, a program of its own${cv:+ ($cv is too old)}. Install $COMPOSE_VERSION from its release on GitHub?" ||
    { fail "Docker Compose is missing: --install-deps installs it"; return 0; }
  arch="$(uname -m)"
  case "$arch" in
    x86_64 | amd64) arch=x86_64 sum="$COMPOSE_SHA_x86_64" ;;
    *) arch=aarch64 sum="$COMPOSE_SHA_aarch64" ;;
  esac
  fetch "https://github.com/docker/compose/releases/download/$COMPOSE_VERSION/docker-compose-linux-$arch" "$TMP/docker-compose"
  if ! echo "$sum  $TMP/docker-compose" | sha256sum -c - >/dev/null 2>&1; then
    fail "Compose does not match its checksum: it was not installed"
    return 0
  fi
  mkdir -p "$(dirname "$COMPOSE_PLUGIN")"
  install -m 755 "$TMP/docker-compose" "$COMPOSE_PLUGIN"
  rm -f "$TMP/docker-compose"
  ok "Compose $COMPOSE_VERSION installed"
}

podman_packages() { # what a distribution splits differently
  if have apt-get; then pkg_install podman netavark aardvark-dns catatonit >/dev/null; else pkg_install podman >/dev/null; fi
}
podman_is_complete() {
  local d init="" dns=""
  [ "$(podman info --format '{{.Host.NetworkBackend}}' 2>/dev/null || true)" = netavark ] || return 1
  for d in /usr/libexec/podman /usr/lib/podman /usr/local/libexec/podman /usr/local/lib/podman /usr/bin; do
    [ ! -x "$d/catatonit" ] || init=1
    [ ! -x "$d/aardvark-dns" ] || dns=1
  done
  [ -n "$init$dns" ] && [ "$init" = "$dns" ]
}

ensure_podman() {
  from_the_manager && return 0
  if ! have podman; then
    step "Podman"
    info "Bragnan runs in containers, here with Podman, from this system's own packages."
    if [ "$DRY" = 1 ]; then
      info "would install Podman with this system's package manager"
      return 0
    fi
    may_install "Podman is not installed. Install it now, with this system's package manager?" ||
      { fail "Podman is not installed: --install-deps installs it"; return 0; }
    podman_packages || { fail "Podman could not be installed with this system's package manager"; return 0; }
    ok "Podman installed"
  fi
  if [ "$(id -u)" != 0 ] && [ "$DRY" = 0 ]; then
    again_as_root "Bragnan uses the system's Podman, which only root can reach." ||
      fail "with Podman, run this installer as root"
    return 0
  fi
  local v
  v="$(podman version --format '{{.Client.Version}}' 2>/dev/null || true)"
  if [ -n "$v" ] && ! version_ge "$v" "$MIN_PODMAN"; then
    fail "Podman $v is too old: $MIN_PODMAN or newer is needed (Debian 13, Ubuntu 24.04, or Docker here)"
    return 0
  fi
  if ! [ -d /run/systemd/system ]; then
    fail "with Podman, Bragnan needs systemd, which starts it again with the machine"
    return 0
  fi
  # A Podman installed without what its packages recommend has no names between containers, or no init for them.
  if [ "$DRY" = 0 ] && ! podman_is_complete; then
    if may_install "This Podman lacks the packages that give containers their names and their first process. Install them now?"; then
      podman_packages || true
    fi
    podman_is_complete || { fail "this Podman is not complete: it needs netavark, aardvark-dns and catatonit"; return 0; }
  fi
  if [ "$DRY" = 0 ] && ! systemctl enable --now podman.socket >/dev/null 2>&1; then
    fail "Podman's socket does not start: systemctl status podman.socket"
    return 0
  fi
  compose_of_podman
}

# Podman does not start containers again with the machine by itself, except those marked "always".
start_with_the_machine() { # unit, filter of its containers
  have podman || return 0
  on_podman && [ "$(id -u)" = 0 ] && ! from_the_manager || return 0
  local filters="--filter restart-policy=on-failure --filter $2"
  if [ "$DRY" = 1 ]; then
    info "would start its containers with the machine ($1.service)"
    return 0
  fi
  cat >"/etc/systemd/system/$1.service" <<EOF
# Written by Bragnan's installer: starts its containers with the machine.
[Unit]
Description=The containers of Bragnan ($1)
Wants=network-online.target
After=network-online.target podman.socket $SANDBOX_ENGINE_UNIT.socket

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=$(command -v podman) start --all $filters
ExecStop=$(command -v podman) stop --all $filters
TimeoutStopSec=120

[Install]
WantedBy=multi-user.target
EOF
  systemctl daemon-reload
  # Not started now, since they run: at the next start of the machine.
  systemctl enable "$1.service" >/dev/null 2>&1 || warn "$1.service could not be turned on: Bragnan will not start again with the machine"
}
forget_unit() { # unit
  [ -f "/etc/systemd/system/$1" ] && [ "$(id -u)" = 0 ] || return 0
  systemctl disable "$1" >/dev/null 2>&1 || true
  rm -f "/etc/systemd/system/$1"
  systemctl daemon-reload || true
}

# The Podman service of the assistant's programs: whatever a container asks for, it runs under gVisor.
sandbox_engine() {
  local podman
  podman="$(command -v podman)"
  cat >"/etc/systemd/system/$SANDBOX_ENGINE_UNIT.socket" <<EOF
# Written by Bragnan's installer (docs/operations/podman.md).
[Unit]
Description=Podman for the programs of Bragnan, each under gVisor

[Socket]
ListenStream=$SANDBOX_ENGINE_SOCKET
SocketMode=0660

[Install]
WantedBy=sockets.target
EOF
  cat >"/etc/systemd/system/$SANDBOX_ENGINE_UNIT.service" <<EOF
# Written by Bragnan's installer (docs/operations/podman.md).
[Unit]
Description=Podman for the programs of Bragnan, each under gVisor
Requires=$SANDBOX_ENGINE_UNIT.socket
After=$SANDBOX_ENGINE_UNIT.socket

[Service]
Type=exec
KillMode=process
ExecStart=$podman --runtime runsc system service --time 60
EOF
  systemctl daemon-reload
  systemctl enable --now "$SANDBOX_ENGINE_UNIT.socket" >/dev/null 2>&1
}
podman_sandbox() { podman --url "unix://$SANDBOX_ENGINE_SOCKET" "$@"; }

ensure_docker() {
  if without_containers; then
    [ "$(uname -s)" = Linux ] || die "without containers, Bragnan needs Linux: use Docker here"
    ensure_native
    return 0
  fi
  [ "$(uname -s)" = Linux ] || return 0
  # Neither is here: the person chooses.
  if ! on_podman && [ -z "$ENGINE_ASKED" ] && ! have docker && [ "$DRY" = 0 ] && [ "$INSTALL_DEPS" = 0 ] && can_ask; then
    step "What runs the containers"
    say "  Bragnan runs in containers. Docker is the usual choice. Podman does the same without a service that"
    say "  runs all the time, and comes from this system's own packages."
    if ! confirm_yes "  Docker? (no: Podman)"; then
      ENGINE=podman
      podman_as_docker
    fi
  fi
  if on_podman; then ensure_podman; return 0; fi
  if ! have docker; then
    step "Docker"
    info "Bragnan runs in containers: it needs Docker Engine with its Compose plugin."
    if [ "$DRY" = 1 ]; then
      if [ "$INSTALL_DEPS" = 1 ]; then
        info "would install them with Docker's script (https://get.docker.com)"
      elif can_ask; then
        info "would offer to install them with Docker's script (https://get.docker.com)"
      else
        fail "Docker is not installed: add --install-deps to install it with Docker's script, or run: curl -fsSL https://get.docker.com | sudo sh"
      fi
      return 0
    fi
    if ! may_install "Docker is not installed. Install Docker Engine and Compose now, with Docker's official script (get.docker.com)?"; then
      fail "Docker is not installed. Install it with: curl -fsSL https://get.docker.com | sudo sh (or see https://docs.docker.com/engine/install/), then run this again; --install-deps does it for you"
      return 0
    fi
    if [ "$(id -u)" != 0 ] && ! have sudo; then
      fail "installing Docker needs root: run this installer as root (sudo is not available)"
      return 0
    fi
    tmpdir
    fetch https://get.docker.com "$TMP/get-docker.sh"
    if ! as_root sh "$TMP/get-docker.sh"; then
      fail "Docker's script could not install Docker on this system: see https://docs.docker.com/engine/install/"
      return 0
    fi
    have systemctl && as_root systemctl enable --now docker >/dev/null 2>&1 || true
    ok "Docker installed"
  fi
  if ! docker info >/dev/null 2>&1; then
    if as_root docker info >/dev/null 2>&1; then
      again_as_root "Docker works only as root here (this user is not in the docker group)." || true
      return 0
    fi
    if have systemctl && [ "$DRY" = 0 ] && may_install "Docker is installed but not running. Start it now (systemctl enable --now docker)?"; then
      as_root systemctl enable --now docker >/dev/null 2>&1 || true
      for _ in 1 2 3 4 5 6 7 8 9 10; do docker info >/dev/null 2>&1 && break; sleep 1; done
      docker info >/dev/null 2>&1 || again_as_root "Docker started, but this user cannot use it." || true
    fi
    return 0
  fi
  local cv
  cv="$(docker compose version --short 2>/dev/null | sed 's/^v//' || true)"
  if [ -z "$cv" ] || ! version_ge "$cv" "$MIN_COMPOSE"; then
    [ "$DRY" = 1 ] && { info "would offer to install or update the Docker Compose plugin"; COMPOSE_COMES=1; return 0; }
    if may_install "Docker Compose ${cv:+$cv is too old}${cv:-is missing}: install or update the plugin (docker-compose-plugin)?"; then
      pkg_install docker-compose-plugin >/dev/null 2>&1 || info "the package manager could not install docker-compose-plugin"
    fi
  fi
}

# ---------------------------------------------------------------------------------------------
# Preflight

version_ge() { [ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -n 1)" = "$2" ]; }

port_busy() { # port: something on this machine listens on it
  local p="$1" hex
  hex="$(printf '%04X' "$p")"
  if awk -v p="$hex" 'FNR > 1 { n = split($2, a, ":"); if (a[n] == p && $4 == "0A") f = 1 } END { exit !f }' \
    /proc/net/tcp /proc/net/tcp6 2>/dev/null; then
    return 0
  fi
  local published
  published="$(docker ps --format '{{.Ports}}' 2>/dev/null || true)"
  [[ "$published" =~ (^|[[:space:],:])$p- ]] && return 0
  return 1
}
free_port() { # from
  local p="$1"
  while [ "$p" -le 65000 ]; do
    port_busy "$p" || { echo "$p"; return 0; }
    p=$((p + 1))
  done
  return 1
}
project_taken() { # name: containers or volumes of that compose project that are not this install
  local p="$1"
  [ "$p" = "$(project)" ] && installed && return 1
  [ ! -e "/etc/systemd/system/$p.target" ] || return 0
  [ -n "$(docker ps -aq --filter "label=com.docker.compose.project=$p" 2>/dev/null)" ] && return 0
  [ -n "$(docker volume ls -q --filter "label=com.docker.compose.project=$p" 2>/dev/null)" ] && return 0
  return 1
}

# The Linux of a Windows PC. sudo and curl | bash lose the variables of WSL: the kernel says it.
in_wsl() { case $(uname -r) in *microsoft* | *Microsoft*) return 0 ;; *) return 1 ;; esac; }

preflight_engine() { # Docker or Podman, and Compose: no when the rest cannot be checked without it
  if on_podman && ! have podman && ! from_the_manager; then
    [ "$DRY" = 1 ] || fail "Podman is not installed (--install-deps installs it)"
    info "Podman would be installed first; its checks follow then"
    return 1
  fi
  if ! have docker; then
    if [ "$DRY" = 1 ] && { [ "$INSTALL_DEPS" = 1 ] || can_ask; }; then
      info "Docker would be installed first; its checks follow then"
    elif [ "$DRY" = 0 ]; then
      fail "Docker is not installed: \`install\` offers to install it (or add --install-deps), or see https://docs.docker.com/engine/install/"
    fi
    return 1
  fi
  if ! docker info >/dev/null 2>&1; then
    fail "$(engine_name) does not answer: start it, or run this as a user allowed to use it"
    return 1
  fi
  if on_podman; then
    from_the_manager || ok "Podman $(podman version --format '{{.Client.Version}}' 2>/dev/null)"
  else
    ok "Docker $(docker version --format '{{.Server.Version}}' 2>/dev/null)"
  fi
  local cv
  cv="$(docker compose version --short 2>/dev/null | sed 's/^v//' || true)"
  if [ "$COMPOSE_COMES" = 1 ]; then
    info "Docker Compose would come first"
  elif [ -z "$cv" ]; then
    fail "Docker Compose v2 is missing (the docker-compose-plugin package)"
  elif ! version_ge "$cv" "$MIN_COMPOSE"; then
    fail "Docker Compose $cv is too old: $MIN_COMPOSE or newer is needed"
  else ok "Docker Compose $cv"; fi
  if rootless; then
    info "Docker runs rootless"
  fi
}

preflight() { # sets the port, the project and the TLS choice
  step "Looking at this machine"
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os" in
    Linux) ok "Linux${D} $(. /etc/os-release 2>/dev/null && echo "${PRETTY_NAME:-}")${N}" ;;
    *) die "unsupported system: $os (Bragnan runs on Linux with Docker)" ;;
  esac
  case "$arch" in
    x86_64 | amd64 | aarch64 | arm64) ;;
    *) die "unsupported processor: $arch (images exist for amd64 and arm64)" ;;
  esac
  ok "processor $arch"
  if in_wsl; then
    case "$(uname -r)" in
      *WSL2* | *microsoft-standard*) ok "Windows, in WSL 2" ;;
      *) fail "this is WSL 1, where Docker does not run: in PowerShell, wsl --set-version ${WSL_DISTRO_NAME:-<name>} 2" ;;
    esac
    # Only Docker needs it. Where Docker answers there is nothing to say: in the manager's container, which updates
    # Bragnan and has no systemd of its own, and with Docker Desktop, which runs in another Linux.
    [ -d /run/systemd/system ] || docker info >/dev/null 2>&1 ||
      fail "systemd is off in this Linux, and Docker needs it: write [boot] then systemd=true in /etc/wsl.conf, run wsl --shutdown in PowerShell, and open this Linux again"
  fi

  local mem_kb cpus avail_kb where
  mem_kb="$(awk '/^MemTotal:/ { print $2 }' /proc/meminfo 2>/dev/null || echo 0)"
  cpus="$(nproc 2>/dev/null || echo 1)"
  if [ "${mem_kb:-0}" -gt 0 ]; then
    if [ "$mem_kb" -lt 1500000 ]; then
      fail "$((mem_kb / 1024)) MB of memory: Bragnan needs at least 2 GB"
    elif [ "$mem_kb" -lt 3800000 ]; then
      warn "$((mem_kb / 1024)) MB of memory: enough to start, 4 GB is comfortable"
    else ok "$((mem_kb / 1024 / 1024)) GB of memory"; fi
  fi
  if [ "$cpus" -lt 2 ]; then warn "$cpus processor core: 2 or more are recommended"; else ok "$cpus processor cores"; fi
  where="$DIR"
  while [ ! -d "$where" ]; do where="$(dirname "$where")"; done
  avail_kb="$(df -Pk "$where" | awk 'NR == 2 { print $4 }')"
  # Without containers, a new version is a folder beside the one that runs, and its download.
  if without_containers && [ "$avail_kb" -lt 3145728 ]; then
    fail "$((avail_kb / 1024)) MB free under $where: without containers, a version needs 3 GB there, plus your files"
  elif [ "$avail_kb" -lt 2097152 ]; then
    fail "$((avail_kb / 1024)) MB free under $where: Bragnan needs at least 2 GB, plus your files"
  elif [ "$avail_kb" -lt 10485760 ]; then
    warn "$((avail_kb / 1024 / 1024)) GB free under $where: 10 GB or more is recommended"
  else ok "$((avail_kb / 1024 / 1024)) GB free under $where"; fi

  if without_containers; then
    ok "without containers: services of this machine (systemd $(systemctl --version 2>/dev/null | awk 'NR == 1 { print $2 }'))"
    if have podman; then ok "Podman $(podman version --format '{{.Client.Version}}' 2>/dev/null), for the parts that stay in containers"; fi
    running || native_ports
  else
    preflight_engine || return 0
  fi

  # Existing install in this directory.
  if installed; then
    ok "Bragnan is already installed in $DIR (project $(project)); its settings and data are kept"
  elif [ -e "$DIR" ] && [ -n "$(ls -A "$DIR" 2>/dev/null)" ]; then
    fail "$DIR exists and is not empty: choose another --dir"
  fi

  # Other things on this machine.
  local containers others=""
  containers="$(docker ps -q 2>/dev/null | wc -l | tr -d ' ')"
  if running; then containers=$((containers - $(dc ps -q | wc -l))); fi
  [ "$containers" -gt 0 ] && others="$containers running container(s)"
  local web
  for web in nginx apache2 httpd caddy traefik haproxy; do
    if pgrep -x "$web" >/dev/null 2>&1; then others="${others:+$others, }$web"; fi
  done
  if [ -n "$others" ]; then
    warn "this machine is not empty ($others). Bragnan will run beside them without touching them:"
    if without_containers; then info "its own services, accounts and folder"; else info "its own containers, network and volumes, under its own project name"; fi
    info "the web app on ${BIND:-127.0.0.1} and a free port; ports 80 and 443 only with --domain when they are free"
    COEXIST=1
  else
    if without_containers; then ok "no web server runs here yet"; else ok "nothing else runs in $(engine_name) here"; fi
  fi

  # Project name.
  local p="${PROJECT:-$(project)}"
  p="${p:-bragnan}"
  if project_taken "$p"; then
    if [ -n "$PROJECT" ]; then
      fail "the Compose project $p already exists here (containers or volumes): choose another --project"
    else
      local n=2
      while project_taken "bragnan-$n"; do n=$((n + 1)); done
      warn "a Compose project named $p already exists here: this install will be bragnan-$n"
      p="bragnan-$n"
    fi
  fi
  PROJECT_NAME="$p"

  # Web port.
  local mine=0 want
  running && mine=1
  want="${HTTP_PORT:-$(env_get BRAGNAN_HTTP_PORT)}"
  want="${want:-3000}"
  if [ "$mine" = 1 ] && [ "$want" = "$(env_get BRAGNAN_HTTP_PORT)" ]; then
    ok "port $want: Bragnan's web app"
  elif port_busy "$want"; then
    if [ -n "$HTTP_PORT" ]; then
      fail "port $want is in use by another program: choose another --http-port"
    else
      local f
      f="$(free_port $((want + 1)))" || die "no free port found"
      warn "port $want is in use by another program: the web app will use $f"
      want="$f"
    fi
  else
    ok "port $want is free for the web app"
  fi
  PORT_CHOSEN="$want"

  # TLS.
  local tls="${TLS:-}"
  if [ -z "$tls" ]; then
    case ",$(env_get COMPOSE_PROFILES)," in *,tls,*) tls=caddy ;; *) tls=none ;; esac
  fi
  local domain="${DOMAIN:-$(env_get BRAGNAN_DOMAIN)}"
  if [ "$tls" = caddy ]; then
    containers_here || fail "--tls caddy runs in a container, which needs Podman (--install-deps installs it)"
    [ -n "$domain" ] || fail "--tls caddy needs --domain"
    local caddy_mine=0
    [ "$mine" = 1 ] && [ -n "$(dc ps -q caddy 2>/dev/null)" ] && caddy_mine=1
    if [ "$caddy_mine" = 0 ]; then
      local busy=""
      port_busy 80 && busy="80"
      port_busy 443 && busy="${busy:+$busy and }443"
      if [ -n "$busy" ]; then
        fail "port $busy is used by another web server, so Caddy cannot take it. Run with --tls none and point that server at 127.0.0.1:$PORT_CHOSEN"
      else ok "ports 80 and 443 are free for Caddy"; fi
    fi
    [ -z "$domain" ] || check_dns "$domain"
  fi
  TLS_CHOSEN="$tls"
  DOMAIN_CHOSEN="$domain"
}

# --- The domain name ---
#
# Caddy gets a certificate only once the name points here, so the installer says which records to
# create, looks again when asked, and never stops for it.

DNS_STATE=""  # ok, missing, elsewhere, mixed (an old address beside the right one), cloudflare, unknown
DNS_FOUND=""  # what the name points to
DNS_WRONG=""  # those that are not this machine
DNS_WARNING="" # what check_dns warned about
DNS_PUBLIC=0  # 1: ask public resolvers too, whose answer is not the "no such name" kept here
OUTSIDE_V4="" # what the internet sees, when no address of this machine is a public one

is_v4() { [[ "$1" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]]; }
v4_number() { local IFS=. a b c d; read -r a b c d <<<"$1"; echo $(((10#$a << 24) + (10#$b << 16) + (10#$c << 8) + 10#$d)); }
v4_in() { # address range/bits
  local bits="${2#*/}"
  [ $(($(v4_number "$1") >> (32 - bits))) = $(($(v4_number "${2%/*}") >> (32 - bits))) ]
}
public_address() { # one people on the internet can reach
  local r
  if is_v4 "$1"; then
    for r in 0.0.0.0/8 10.0.0.0/8 100.64.0.0/10 127.0.0.0/8 169.254.0.0/16 172.16.0.0/12 192.0.0.0/24 \
      192.168.0.0/16 198.18.0.0/15 224.0.0.0/3; do
      ! v4_in "$1" "$r" || return 1
    done
    return 0
  fi
  case "$1" in 2001:db8:* | 2002:*) return 1 ;; 2*:* | 3*:*) return 0 ;; esac
  return 1
}
# https://www.cloudflare.com/ips/
CLOUDFLARE_V4="173.245.48.0/20 103.21.244.0/22 103.22.200.0/22 103.31.4.0/22 141.101.64.0/18 108.162.192.0/18
  190.93.240.0/20 188.114.96.0/20 197.234.240.0/22 198.41.128.0/17 162.158.0.0/15 104.16.0.0/13 104.24.0.0/14
  172.64.0.0/13 131.0.72.0/22"
cloudflare_address() {
  local r
  if is_v4 "$1"; then
    for r in $CLOUDFLARE_V4; do ! v4_in "$1" "$r" || return 0; done
    return 1
  fi
  case "$1" in 2400:cb00:* | 2606:4700:* | 2803:f800:* | 2405:b500:* | 2405:8100:* | 2a06:98c[0-7]:* | 2c0f:f248:*) return 0 ;; esac
  return 1
}
local_addresses() { # of this machine's network cards, without the short-lived IPv6 ones
  {
    ip -o addr show scope global 2>/dev/null | grep -vE ' (temporary|deprecated|tentative)' |
      awk '{ sub("/.*", "", $4); print $4 }' || true
  } | grep . || hostname -I 2>/dev/null | tr ' ' '\n' | grep . || true
}
public_v4() { # this server's, or nothing
  local a
  for a in $(local_addresses); do
    if is_v4 "$a" && public_address "$a"; then echo "$a"; return; fi
  done
  echo "$OUTSIDE_V4"
}
public_v6() {
  local a
  for a in $(local_addresses); do
    if ! is_v4 "$a" && public_address "$a"; then echo "$a"; return; fi
  done
}
# Behind NAT (most cloud servers) only the outside knows the address: it is asked once, and told
# nothing but the request itself.
ask_outside_v4() {
  [ -z "$(public_v4)" ] && have curl || return 0
  local from a
  for from in https://checkip.amazonaws.com https://ipv4.icanhazip.com; do
    a="$(curl -4 -fsS --proto '=https' --tlsv1.2 --max-time 5 "$from" 2>/dev/null | tr -d '[:space:]' || true)"
    if is_v4 "$a" && public_address "$a"; then OUTSIDE_V4="$a"; return 0; fi
  done
}
resolve() { # name -> its addresses, one per line
  local found from kind
  found="$(getent ahosts "$1" 2>/dev/null | awk '{ print $1 }' | sort -u || true)"
  if [ -z "$found" ] && [ "$DNS_PUBLIC" = 1 ] && have curl; then
    for from in https://cloudflare-dns.com/dns-query https://dns.google/resolve; do
      found="$(for kind in A AAAA; do
        curl -fsS --proto '=https' --tlsv1.2 --max-time 5 -H 'accept: application/dns-json' \
          "$from?name=$1&type=$kind" 2>/dev/null | grep -oE '"data": ?"[0-9a-fA-F.:]+"' | cut -d'"' -f4 || true
      done | grep -E '^([0-9]+\.){3}[0-9]+$|:' | sort -u || true)"
      [ -z "$found" ] || break
    done
  fi
  [ -z "$found" ] || printf '%s\n' "$found"
}
look_up() { # name: sets DNS_STATE, DNS_FOUND and DNS_WRONG, says nothing
  local a here right=0
  DNS_STATE=unknown DNS_FOUND="" DNS_WRONG=""
  have getent || return 0
  DNS_FOUND="$(resolve "$1" | tr '\n' ' ')"
  DNS_FOUND="${DNS_FOUND% }"
  if [ -z "$DNS_FOUND" ]; then DNS_STATE=missing; return 0; fi
  for a in $DNS_FOUND; do
    if cloudflare_address "$a"; then DNS_STATE=cloudflare; return 0; fi
  done
  here=" $(local_addresses | tr '\n' ' ')$OUTSIDE_V4 "
  for a in $DNS_FOUND; do
    case "$here" in *" $a "*) right=1 ;; *) DNS_WRONG="${DNS_WRONG:+$DNS_WRONG }$a" ;; esac
  done
  if [ -z "$DNS_WRONG" ]; then DNS_STATE=ok
  elif [ "$right" = 1 ]; then DNS_STATE=mixed
  else DNS_STATE=elsewhere; fi
}
dns_records() { # name: what to create where the domain is managed
  local v4 v6
  v4="$(public_v4)"
  v6="$(public_v6)"
  say "    Where you manage the domain (your registrar, Cloudflare…), create:"
  say ""
  printf '      %-6s %-32s %s\n' "Type" "Name" "Value"
  if [ -n "$v4" ] || [ -z "$v6" ]; then
    printf '      %-6s %-32s %s\n' A "$1" "${v4:-the public IPv4 address of this server}"
  fi
  [ -z "$v6" ] || printf '      %-6s %-32s %s\n' AAAA "$1" "$v6"
  say ""
  say "    On Cloudflare, choose \"DNS only\" (grey cloud) until Bragnan has its certificate."
}
check_dns() { # name: looks and says
  look_up "$1"
  if [ "$DNS_STATE" = missing ] || [ "$DNS_STATE" = elsewhere ]; then
    ask_outside_v4
    [ -z "$OUTSIDE_V4" ] || look_up "$1"
  fi
  DNS_WARNING=""
  case "$DNS_STATE" in
    ok) ok "$1 points to this machine" ;;
    unknown) info "cannot check DNS here (no getent)" ;;
    missing) DNS_WARNING="$1 does not point anywhere yet: Caddy gets a certificate once it points to this machine" ;;
    elsewhere) DNS_WARNING="$1 points to $DNS_FOUND, not to an address of this machine (fine behind a load balancer)" ;;
    mixed) DNS_WARNING="$1 also points to $DNS_WRONG, which is not this machine: remove that record, or the certificate may fail" ;;
    cloudflare) DNS_WARNING="$1 goes through Cloudflare's proxy: use its SSL mode \"Full (strict)\", and \"DNS only\" until Bragnan has its certificate. It refuses uploads over 100 MB" ;;
  esac
  [ -z "$DNS_WARNING" ] || warn "$DNS_WARNING"
  case "$DNS_STATE" in missing | elsewhere) dns_records "$1" ;; esac
}
forget_warning() { # text: it no longer applies
  local w
  local -a kept=()
  for w in "${WARNINGS[@]}"; do [ "$w" = "$1" ] || kept+=("$w"); done
  WARNINGS=("${kept[@]}")
}
wait_for_dns() { # name: on a terminal, looks again as many times as asked; never compulsory
  can_ask && [ "$DRY" = 0 ] || return 0
  while :; do
    case "$DNS_STATE" in missing | elsewhere | mixed) ;; *) return 0 ;; esac
    say ""
    say "  1. Look again (a new record takes from a few seconds to an hour to be seen)"
    say "  2. Go on: Bragnan is installed now, and gets its certificate once the name points here"
    ask "  Your choice (1 or 2)" 1
    case "$REPLY" in
      1) ;;
      2) return 0 ;;
      *) continue ;;
    esac
    [ -z "$DNS_WARNING" ] || forget_warning "$DNS_WARNING"
    DNS_PUBLIC=1
    check_dns "$1"
  done
}
dns_reminder() { # at the very end, when the name still does not point here
  local d
  d="$(env_get BRAGNAN_DOMAIN)"
  [ -n "$d" ] && has_profile tls || return 0
  case "$DNS_STATE" in missing | elsewhere) ;; *) return 0 ;; esac
  DNS_PUBLIC=1
  look_up "$d"
  case "$DNS_STATE" in missing | elsewhere) ;; *) return 0 ;; esac
  say ""
  say "  ${B}Before https://$d opens${N}"
  dns_records "$d"
  say "    The certificate then comes by itself within a few minutes. To ask for it at once:"
  say "      $(compose_words) restart caddy"
}

preflight_result() {
  if [ "$PROBLEMS" -gt 0 ]; then
    die "nothing was changed: $WRONG"
  fi
}

# ---------------------------------------------------------------------------------------------
# Deployment files

fetch() { # url file
  case "$1" in https://*) ;; *) die "refusing to download over anything but https: $1" ;; esac
  if have curl; then
    curl -fsSL --proto '=https' --tlsv1.2 -o "$2" "$1"
  elif have wget; then
    wget -q --https-only -O "$2" "$1"
  else die "curl or wget is needed to download $1"; fi
}

sha_of() { sha256sum "$1" | cut -d' ' -f1; }

verify() { # file expected-hash
  local got
  got="$(sha_of "$1")"
  [ "$got" = "$2" ] || die "checksum mismatch for $(basename "$1"): expected $2, got $got. Nothing was changed."
  ok "checksum of $(basename "$1") verified"
}

# Where compose.yml, Caddyfile and initdb/ come from: a release tarball (on disk or downloaded,
# checked against its SHA-256), this checkout, or the install itself.
resolve_source() { # mode: install | update
  local mode="$1"
  if [ -n "$BUNDLE" ]; then
    [ -f "$BUNDLE" ] || die "no such file: $BUNDLE"
    local want="$BUNDLE_SHA"
    if [ -z "$want" ] && [ -f "$BUNDLE.sha256" ]; then want="$(cut -d' ' -f1 <"$BUNDLE.sha256")"; fi
    if [ -z "$want" ] && [ -f "$(dirname "$BUNDLE")/SHA256SUMS" ]; then
      want="$(awk -v f="$(basename "$BUNDLE")" '$2 == f || $2 == "*" f { print $1 }' "$(dirname "$BUNDLE")/SHA256SUMS")"
    fi
    [ -n "$want" ] || die "no checksum for $BUNDLE: give --sha256, or put $(basename "$BUNDLE").sha256 or SHA256SUMS beside it"
    verify "$BUNDLE" "$want"
    unpack "$BUNDLE"
    SOURCE_DESC="$(basename "$BUNDLE")"
    return
  fi
  if [ -f "$SCRIPT_DIR/../compose/compose.yml" ] && [ -f "$SCRIPT_DIR/../compose/initdb/01-roles.sh" ]; then
    SRC="$(cd "$SCRIPT_DIR/../compose" && pwd)"
    SOURCE_DESC="this checkout ($SRC)"
    return
  fi
  local base="${RELEASE_BASE:-$RELEASE_BASE_DEFAULT}"
  local v="$VERSION_CHOSEN"
  if ! placeholder "$base" && [ "$v" != latest ]; then
    tmpdir
    local name="bragnan-deploy-$v.tar.gz"
    info "downloading $name and SHA256SUMS from $base/v$v"
    fetch "$base/v$v/SHA256SUMS" "$TMP/SHA256SUMS"
    fetch "$base/v$v/$name" "$TMP/$name"
    local want
    want="$(awk -v f="$name" '$2 == f || $2 == "*" f { print $1 }' "$TMP/SHA256SUMS")"
    [ -n "$want" ] || die "SHA256SUMS of v$v does not list $name"
    verify "$TMP/$name" "$want"
    unpack "$TMP/$name"
    SOURCE_DESC="release v$v"
    return
  fi
  if [ "$mode" = install ] && [ -f "$SCRIPT_DIR/compose.yml" ] && [ -f "$SCRIPT_DIR/initdb/01-roles.sh" ]; then
    SRC="$SCRIPT_DIR"
    SOURCE_DESC="the files beside this script"
    return
  fi
  die "cannot find the deployment files: run this from a release tarball or a checkout, or give --bundle FILE (or --release-base URL with --version)"
}

unpack() {
  tmpdir
  mkdir -p "$TMP/bundle"
  tar -xzf "$1" -C "$TMP/bundle" --no-same-owner --no-same-permissions
  local c
  c="$(find "$TMP/bundle" -maxdepth 3 -name compose.yml -type f | head -n 1)"
  [ -n "$c" ] || die "$(basename "$1") has no compose.yml"
  SRC="$(dirname "$c")"
  [ -f "$SRC/initdb/01-roles.sh" ] && [ -f "$SRC/Caddyfile" ] || die "$(basename "$1") is incomplete"
}

place() { # source target mode: copy, keeping the previous version when it differs
  local s="$1" t="$2" m="$3"
  if [ -f "$t" ] && cmp -s "$s" "$t"; then
    [ "$DRY" = 1 ] || chmod "$m" "$t"
    return 0
  fi
  if [ -f "$t" ]; then
    run cp -p "$t" "$t.before-$STAMP"
    info "${t#"$DIR"/} changed; the previous one is kept as ${t#"$DIR"/}.before-$STAMP"
  fi
  run install -m "$m" "$s" "$t"
}

place_files() {
  step "Writing the deployment files to $DIR ($SOURCE_DESC)"
  run mkdir -p "$DIR" "$DIR/initdb" "$DIR/secrets" "$DIR/backups"
  run chmod 700 "$DIR" "$DIR/backups"
  # The server reads its key by name as user 10001; it cannot list the directory.
  run chmod 711 "$DIR/secrets"
  run chmod 755 "$DIR/initdb"
  place "$SRC/compose.yml" "$DIR/compose.yml" 644
  place "$SRC/Caddyfile" "$DIR/Caddyfile" 644
  place "$SRC/initdb/01-roles.sh" "$DIR/initdb/01-roles.sh" 755
  if [ "$SCRIPT_PATH" != "$DIR/install.sh" ]; then place "$SCRIPT_PATH" "$DIR/install.sh" 700; fi
  [ "$DRY" = 1 ] || ok "compose.yml, Caddyfile, initdb/ and install.sh are in place"
}

# ---------------------------------------------------------------------------------------------
# Settings

choose_version() {
  VERSION_CHOSEN="${VERSION:-}"
  if [ -z "$VERSION_CHOSEN" ] && ! placeholder "$INSTALLER_VERSION"; then VERSION_CHOSEN="$INSTALLER_VERSION"; fi
  if [ -z "$VERSION_CHOSEN" ]; then VERSION_CHOSEN="$(env_get BRAGNAN_VERSION)"; fi
  VERSION_CHOSEN="${VERSION_CHOSEN:-latest}"
}

choose_images() {
  local prefix="$IMAGE_PREFIX"
  if [ -z "$prefix" ] && ! placeholder "$IMAGE_PREFIX_DEFAULT"; then prefix="$IMAGE_PREFIX_DEFAULT"; fi
  SERVER_CHOSEN="$SERVER_IMAGE"
  WEB_CHOSEN="$WEB_IMAGE"
  # An explicit prefix wins over .env; .env wins over this installer's default.
  if [ -z "$SERVER_CHOSEN" ] && [ -n "$IMAGE_PREFIX" ]; then SERVER_CHOSEN="${prefix%/}/bragnan-server"; fi
  if [ -z "$WEB_CHOSEN" ] && [ -n "$IMAGE_PREFIX" ]; then WEB_CHOSEN="${prefix%/}/bragnan-web"; fi
  SERVER_CHOSEN="${SERVER_CHOSEN:-$(env_get BRAGNAN_SERVER_IMAGE)}"
  WEB_CHOSEN="${WEB_CHOSEN:-$(env_get BRAGNAN_WEB_IMAGE)}"
  if [ -z "$SERVER_CHOSEN" ] && [ -n "$prefix" ]; then SERVER_CHOSEN="${prefix%/}/bragnan-server"; fi
  if [ -z "$WEB_CHOSEN" ] && [ -n "$prefix" ]; then WEB_CHOSEN="${prefix%/}/bragnan-web"; fi
  [ -n "$SERVER_CHOSEN" ] && [ -n "$WEB_CHOSEN" ] ||
    die "where are the images? Give --image-prefix ghcr.io/<owner> (or --server-image and --web-image)"
}

choose_url() {
  local current
  current="$(env_get BRAGNAN_PUBLIC_URL)"
  if [ -n "$URL" ]; then
    URL_CHOSEN="$URL"
  elif [ -n "$DOMAIN_CHOSEN" ] && [ "$TLS_CHOSEN" = caddy ]; then
    URL_CHOSEN="https://$DOMAIN_CHOSEN"
  elif [ -n "$current" ]; then
    URL_CHOSEN="$current"
  else
    URL_CHOSEN="http://127.0.0.1:$PORT_CHOSEN"
    if [ "${LOCAL_ONLY:-0}" = 0 ] && can_ask; then
      ask "Address people will type to reach Bragnan (your reverse proxy's https address, or this one to try it here)" "$URL_CHOSEN"
      URL_CHOSEN="$REPLY"
    fi
  fi
  [[ "$URL_CHOSEN" =~ ^https?://[^/[:space:]]+$ ]] || die "the address must be like https://bragnan.example.org"
  case "$URL_CHOSEN" in
    http://127.0.0.1* | http://localhost* | http://\[::1\]*)
      info "the address is local: it works from this machine only; give --url (or --domain) for others" ;;
    http://*) warn "the address is plain http: sign-in cookies will not be marked secure. Put https in front." ;;
  esac
}

profiles_with_tls() { # current-profiles tls-choice
  local out="" p
  local -a list=()
  IFS=, read -r -a list <<<"$1"
  for p in "${list[@]}"; do [ -n "$p" ] && [ "$p" != tls ] && out="${out:+$out,}$p"; done
  [ "$2" = caddy ] && out="${out:+$out,}tls"
  printf '%s' "$out"
}

write_env() {
  step "Writing the settings ($ENV_FILE)"
  if [ ! -f "$ENV_FILE" ]; then
    if [ "$DRY" = 1 ]; then
      info "would create .env (mode 600)"
    else
      cat >"$ENV_FILE" <<EOF
# Bragnan settings, written by install.sh. Mode 600; never share this file.
# Every setting of .env.example in the Bragnan repository can be added here; then run
# ./install.sh install again (or docker compose up -d) to apply it.
EOF
      chmod 600 "$ENV_FILE"
    fi
  fi
  env_put COMPOSE_PROJECT_NAME "$PROJECT_NAME"
  env_put BRAGNAN_ENGINE "$ENGINE"
  if on_podman; then env_put BRAGNAN_RESTART "$PODMAN_RESTART"; fi
  env_put BRAGNAN_PUBLIC_URL "$URL_CHOSEN"
  local bind="${BIND:-$(env_get BRAGNAN_HTTP_BIND)}"
  env_put BRAGNAN_HTTP_BIND "${bind:-127.0.0.1}"
  env_put BRAGNAN_HTTP_PORT "$PORT_CHOSEN"
  env_put BRAGNAN_DOMAIN "$DOMAIN_CHOSEN"
  env_put COMPOSE_PROFILES "$(profiles_with_tls "$(env_get COMPOSE_PROFILES)" "$TLS_CHOSEN")"
  env_put BRAGNAN_SERVER_IMAGE "$SERVER_CHOSEN"
  env_put BRAGNAN_WEB_IMAGE "$WEB_CHOSEN"
  env_put BRAGNAN_VERSION "$VERSION_CHOSEN"
  # Generated once; never replaced, never printed.
  env_default POSTGRES_SUPERUSER_PASSWORD "$(random_hex)"
  env_default BRAGNAN_DB_OWNER_PASSWORD "$(random_hex)"
  [ -z "$AGE_RECIPIENT" ] || env_put BACKUP_AGE_RECIPIENT "$AGE_RECIPIENT"
  env_default BACKUP_KEEP "${KEEP:-7}"
  [ "$DRY" = 1 ] && return
  chmod 600 "$ENV_FILE"
  ok "settings written; passwords are random and stay in .env"
}

# The accounts of the services and their folders, before a file is given to one of them.
native_accounts() {
  without_containers && [ "$DRY" = 0 ] || return 0
  dc prepare
  server_account
}

pull_policy() { echo "${PULL:-$1}"; }

ensure_db_image() {
  if without_containers; then
    PG_IMAGE=folder # Its programs are in the version's folder.
    return 0
  fi
  PG_IMAGE="$(pg_image)"
  [ -n "$PG_IMAGE" ] || die "cannot read the database image from compose.yml"
  docker image inspect "$PG_IMAGE" >/dev/null 2>&1 || run docker pull -q "$PG_IMAGE" >/dev/null
}

master_key() {
  step "The vault master key"
  if [ -f "$DIR/secrets/master.key" ]; then
    ok "secrets/master.key exists and is kept"
    return
  fi
  if [ "$DRY" = 1 ]; then
    info "would create secrets/master.key: 32 random bytes, owned by user $MASTER_KEY_UID, mode 600"
    return
  fi
  ensure_db_image
  head -c 32 /dev/urandom | base64 >"$DIR/secrets/master.key"
  chmod 600 "$DIR/secrets/master.key"
  # Owned by the server's user, inside its own user namespace when Docker is rootless.
  helper -v "$DIR/secrets:/s" --entrypoint chown "$PG_IMAGE" "$MASTER_KEY_UID:$MASTER_KEY_UID" /s/master.key
  ok "secrets/master.key created (32 random bytes, readable by the server only)"
  warn "keep a copy of this key outside this machine: encrypted backups include it, plain ones do not"
}

# ---------------------------------------------------------------------------------------------
# The code sandbox (docs/operations/sandbox.md, ADR-0044): gVisor unless the person refuses it

has_profile() { [[ ",$(env_get COMPOSE_PROFILES)," == *",$1,"* ]]; }
add_profile() {
  local p
  p="$(env_get COMPOSE_PROFILES)"
  has_profile "$1" || env_put COMPOSE_PROFILES "${p:+$p,}$1"
}
drop_profile() {
  local out="" p
  local -a list=()
  IFS=, read -r -a list <<<"$(env_get COMPOSE_PROFILES)"
  for p in "${list[@]}"; do [ -n "$p" ] && [ "$p" != "$1" ] && out="${out:+$out,}$p"; done
  env_put COMPOSE_PROFILES "$out"
}
gvisor_ready() {
  if on_podman; then
    # Nothing of the machine is in reach from there, and the setting is only written after a proof.
    if from_the_manager; then [ -n "$(env_get BRAGNAN_SANDBOX_ENGINE_SOCKET)" ]; return; fi
    # Podman names runsc whether it is installed or not.
    have runsc && [ -S "$SANDBOX_ENGINE_SOCKET" ]
    return
  fi
  grep -q '"runsc"' <<<"$(docker info --format '{{json .Runtimes}}' 2>/dev/null || true)"
}

# gVisor from gvisor.dev: its Debian package where apt is (it is then updated with the system), its
# release archive checked against its SHA-512 elsewhere, and where the package cannot be had: Google,
# which hosts both, answers 403 to the IPv6 addresses of some hosting companies.
GVISOR_LIST=/etc/apt/sources.list.d/gvisor.list
GVISOR_KEY=/usr/share/keyrings/gvisor-archive-keyring.gpg
GVISOR_RELEASES=https://storage.googleapis.com/gvisor/releases
GVISOR_DOCS=https://gvisor.dev/docs/user_guide/install/
GVISOR_WHY="" # why it is not there, for the messages

# Its versions there are dates (20261222.0). Distributions package one of their own (0.0~20240729.0-7 in
# Ubuntu 26.04), years older, which recent kernels break: it starts nothing and leaves a process behind each
# time (ADR-0127). It never counts as installed.
GVISOR_VERSION='^20[0-9]{6}\.'
gvisor_version() { # of the installed package, empty without one
  have dpkg-query || return 0
  dpkg-query -W -f '${Status}|${Version}' runsc 2>/dev/null | sed -n 's/^.* installed|//p' || true
}
gvisor_packaged() { [[ "$(gvisor_version)" =~ $GVISOR_VERSION ]]; }
gvisor_of_the_distribution() { [ -n "$(gvisor_version)" ] && ! gvisor_packaged; }
# A source that does not work makes every later `apt update` of the server fail: ours goes, unless the
# package came from it. A file somebody else wrote stays.
gvisor_source_off() {
  gvisor_packaged && return 0
  [ -f "$GVISOR_LIST" ] || return 0
  [ -z "$(grep -vE "^deb \[arch=[a-z0-9]+ signed-by=$GVISOR_KEY\] $GVISOR_RELEASES release main\$" "$GVISOR_LIST" || true)" ] || return 0
  as_root rm -f "$GVISOR_LIST" "$GVISOR_KEY"
}
gvisor_fetch() { # url file: over IPv4 when the usual way fails
  fetch "$1" "$2" 2>/dev/null && return 0
  if have curl; then curl -4 -fsSL --proto '=https' --tlsv1.2 -o "$2" "$1"
  else wget -4 -q --https-only -O "$2" "$1"; fi
}
gvisor_apt() {
  local log="$TMP/gvisor.log" version
  gvisor_packaged && return 0
  gvisor_source_off || true
  have gpg || pkg_install gnupg >/dev/null 2>&1 || { GVISOR_WHY="the gnupg package could not be installed"; return 1; }
  gvisor_fetch https://gvisor.dev/archive.key "$TMP/gvisor.key" || { GVISOR_WHY="gvisor.dev could not be reached"; return 1; }
  if [ ! -f "$GVISOR_LIST" ]; then # still there: somebody else's, used as it is
    as_root gpg --dearmor --yes -o "$GVISOR_KEY" "$TMP/gvisor.key" || return 1
    echo "deb [arch=$(dpkg --print-architecture) signed-by=$GVISOR_KEY] $GVISOR_RELEASES release main" |
      as_root tee "$GVISOR_LIST" >/dev/null || return 1
    # apt reads both as a user of its own, whatever the umask of this script.
    as_root chmod 644 "$GVISOR_KEY" "$GVISOR_LIST" || return 1
  fi
  # A source that does not answer is an error here: apt says it in a warning and goes on, and "runsc" is
  # then the distribution's. So is the version named, never the name alone.
  if as_root apt-get update -qq -o "Dir::Etc::sourcelist=$GVISOR_LIST" -o Dir::Etc::sourceparts=- \
    -o APT::Get::List-Cleanup=0 -o APT::Update::Error-Mode=any >"$log" 2>&1; then
    version="$(apt-cache madison runsc 2>/dev/null | awk -F'|' '{ gsub(/ /, "", $2); if ($2 ~ /^20[0-9][0-9][0-9][0-9][0-9][0-9]\./) { print $2; exit } }' || true)"
    if [ -z "$version" ]; then
      echo "E: the source of gvisor.dev has no package for this system" >>"$log"
    elif as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "runsc=$version" >>"$log" 2>&1; then
      return 0
    fi
  fi
  if grep -qE '403 +Forbidden.*\[IP: [0-9a-f]*:' "$log"; then
    GVISOR_WHY="Google, which hosts gVisor, refuses this server's IPv6 address (403 Forbidden)"
  else
    GVISOR_WHY="apt said: $(grep -m 1 '^E: ' "$log" | cut -c4-240 || true)"
  fi
  gvisor_source_off || true
  return 1
}
gvisor_archive() {
  local url ext=tar.bz2 opt=-j
  url="$GVISOR_RELEASES/release/latest/$(uname -m)"
  if have zstd; then
    ext=tar.zstd opt=--zstd
  elif ! have bzip2 && ! pkg_install bzip2 >/dev/null 2>&1; then
    GVISOR_WHY="bzip2 is needed to unpack gVisor and could not be installed"
    return 1
  fi
  if ! gvisor_fetch "$url/gvisor.$ext" "$TMP/gvisor.$ext" || ! gvisor_fetch "$url/gvisor.$ext.sha512" "$TMP/gvisor.$ext.sha512"; then
    GVISOR_WHY="${GVISOR_WHY:+$GVISOR_WHY; }its archive could not be downloaded either, over IPv6 or IPv4"
    return 1
  fi
  if ! (cd "$TMP" && sha512sum -c "gvisor.$ext.sha512" >/dev/null 2>&1); then
    GVISOR_WHY="the download does not match its checksum, so it was not installed"
    return 1
  fi
  as_root tar "$opt" -xf "$TMP/gvisor.$ext" -C /usr/local/bin || { GVISOR_WHY="its archive could not be unpacked"; return 1; }
}
# Docker lists a runtime that starts nothing just the same: one container is really started, as the sandbox
# starts them. Once: a refused one may leave a process behind.
# Removed with its volume: the database's image asks for one.
gvisor_proof() {
  local said name="bragnan-gvisor-proof-$$" image
  if on_podman && from_the_manager; then return 0; fi
  # The database's image is needed anyway; on a platform's server, where it is not known, a tiny one.
  image="$(pg_image 2>/dev/null || true)"
  image="${image:-$(full_image busybox:stable)}"
  docker image inspect "$image" >/dev/null 2>&1 || docker pull -q "$image" >/dev/null 2>&1 ||
    { GVISOR_WHY="the image to try it with ($image) could not be downloaded"; return 1; }
  if on_podman; then
    podman_proof "$name" "$image"
    return
  fi
  said="$(timeout 120 docker run --rm --name "$name" --runtime runsc --network none --cap-drop ALL \
    --security-opt no-new-privileges --read-only --memory 256m --pids-limit 64 \
    --entrypoint /bin/true "$image" 2>&1)" && return 0
  docker rm -f -v "$name" >/dev/null 2>&1 || true
  said="$(grep -v '^$' <<<"$said" | grep -vE "^(See|Run) 'docker " | tail -n 1 | cut -c1-400)"
  GVISOR_WHY="Docker has it, but could not start a container with it: ${said:-no answer within two minutes}"
  return 1
}
# The same with the service of the sandbox, which has to give gVisor without being asked twice.
podman_proof() { # container, image
  local said given
  said="$(podman_sandbox create --name "$1" --network none --cap-drop ALL --security-opt no-new-privileges \
    --read-only --memory 256m --pids-limit 64 --entrypoint /bin/true "$2" 2>&1)" ||
    { GVISOR_WHY="Podman made no container for it: $(tail -n 1 <<<"$said" | cut -c1-400)"; return 1; }
  given="$(podman inspect --format '{{.OCIRuntime}}' "$1" 2>/dev/null || true)"
  if [ "$given" != runsc ]; then
    podman rm -f -v "$1" >/dev/null 2>&1 || true
    GVISOR_WHY="Podman gave its containers ${given:-another runtime} instead of gVisor"
    return 1
  fi
  if said="$(timeout 120 podman start --attach "$1" 2>&1)"; then
    podman rm -f -v "$1" >/dev/null 2>&1 || true
    return 0
  fi
  podman rm -f -v "$1" >/dev/null 2>&1 || true
  GVISOR_WHY="Podman has it, but could not start a container with it: $(grep -v '^$' <<<"$said" | tail -n 1 | cut -c1-400)"
  return 1
}
GVISOR_NEW=0 # 1 once this run installed it
install_gvisor() { # yes when a container really starts with it
  local again=0 question="Install gVisor (runsc) from gvisor.dev now? It gives each program its own kernel."
  if gvisor_ready; then
    [ "$DRY" = 0 ] || return 0
    if gvisor_of_the_distribution; then
      GVISOR_WHY="the one installed is the distribution's ($(gvisor_version)), too old for recent kernels"
    else
      gvisor_proof && return 0
    fi
    warn "gVisor has to be replaced: $GVISOR_WHY"
    again=1 question="Replace it with the current gVisor (runsc) from gvisor.dev now?"
  fi
  [ "$(uname -s)" = Linux ] || { GVISOR_WHY="it needs Linux"; return 1; }
  if [ "$DRY" = 1 ]; then
    info "would install gVisor (runsc) from gvisor.dev and register it with $(engine_name)"
    return 1
  fi
  may_install "$question" ||
    { GVISOR_WHY="${GVISOR_WHY:+$GVISOR_WHY; }nobody said yes to installing it (--install-deps does)"; return 1; }
  [ "$(id -u)" = 0 ] || have sudo || { GVISOR_WHY="installing it needs root"; return 1; }
  tmpdir
  if have apt-get && have dpkg && gvisor_apt; then
    :
  else
    [ -z "$GVISOR_WHY" ] || info "gVisor's package could not be installed ($GVISOR_WHY): trying its archive"
    gvisor_archive || return 1
    info "gVisor comes from its archive, which the system's updates do not renew"
    if gvisor_of_the_distribution; then
      as_root env DEBIAN_FRONTEND=noninteractive apt-get remove -y -qq runsc >/dev/null 2>&1 ||
        warn "the distribution's own runsc package could not be removed: apt remove runsc"
    fi
  fi
  if on_podman; then
    sandbox_engine || { GVISOR_WHY="it is installed, but its Podman service does not start: systemctl status $SANDBOX_ENGINE_UNIT.socket"; return 1; }
    GVISOR_WHY=""
    gvisor_proof || return 1
    GVISOR_NEW=1
    return 0
  fi
  if { [ "$again" = 1 ] || ! gvisor_ready; } && rootless; then
    GVISOR_WHY="it is installed; a Docker without root needs it registered by hand: docs/operations/sandbox.md, Docker without root"
    return 1
  fi
  # Registered again when it is replaced: the program may be in another folder.
  if [ "$again" = 1 ] || ! gvisor_ready; then
    as_root /usr/local/bin/runsc install >/dev/null 2>&1 || as_root runsc install >/dev/null 2>&1 ||
      { GVISOR_WHY="it is installed, but could not be registered with Docker (runsc install)"; return 1; }
    if have systemctl; then as_root systemctl reload docker >/dev/null 2>&1 || true; fi
    sleep 1
    for _ in 1 2 3 4 5 6 7 8 9 10; do gvisor_ready && break; sleep 1; done
  fi
  gvisor_ready || { GVISOR_WHY="it is installed, but Docker does not list it: restart Docker, then run this again"; return 1; }
  GVISOR_WHY=""
  gvisor_proof || return 1
  GVISOR_NEW=1
}
gvisor_by_hand() { # what to do when the installer could not
  say "    To install it by hand: $GVISOR_DOCS"
  say "    then run: sudo $1"
}

service_token() { # name: secrets/NAME.token, random, readable by the server only
  if [ -s "$DIR/secrets/$1.token" ]; then return 0; fi
  ensure_db_image
  random_hex >"$DIR/secrets/$1.token"
  chmod 600 "$DIR/secrets/$1.token"
  helper -v "$DIR/secrets:/s" --entrypoint chown "$PG_IMAGE" "$MASTER_KEY_UID:$MASTER_KEY_UID" "/s/$1.token"
}
rootless() { grep -q rootless <<<"$(docker info --format '{{json .SecurityOptions}}' 2>/dev/null || true)"; }
# The engine's socket on this machine: each person who runs a rootless Docker has their own.
docker_socket() {
  if on_podman; then printf '%s' "$PODMAN_SOCKET"; return 0; fi
  local host="${DOCKER_HOST:-}"
  [ -n "$host" ] || host="$(docker context inspect --format '{{.Endpoints.docker.Host}}' 2>/dev/null || true)"
  case "$host" in unix:///*) printf '%s' "${host#unix://}" ;; *) printf /var/run/docker.sock ;; esac
}
# The group that owns it, as a container sees it. Inside a rootless Docker groups have other numbers:
# its person's own group is 0 there, and the group "docker", when the machine has one, keeps its number.
docker_gid() {
  local socket gid map
  if on_podman; then echo 0; return 0; fi # root's, and nobody else's
  if ! rootless; then stat -c %g /var/run/docker.sock 2>/dev/null || echo 999; return 0; fi
  socket="$(docker_socket)"
  gid="$(stat -Lc %g "$socket" 2>/dev/null || echo 0)"
  # Read from inside already (the manager, a shell of its namespace): this is the number.
  if awk '$1 == 0 && $2 == 0 && $3 == 4294967295 { whole = 1 } END { exit whole }' /proc/self/gid_map; then
    echo "$gid"
    return 0
  fi
  map="/proc/$(cat "$(dirname "$socket")/docker.pid" 2>/dev/null || echo none)/gid_map"
  gid="$(awk -v gid="$gid" 'gid >= $2 && gid < $2 + $3 { print gid - $2 + $1; exit }' "$map" 2>/dev/null || true)"
  echo "${gid:-0}"
}
engine_socket() { # what the services that reach the engine need of it
  local socket
  if on_podman; then
    env_put BRAGNAN_DOCKER_GID 0
    env_put BRAGNAN_DOCKER_SOCKET "$PODMAN_SOCKET"
    return 0
  fi
  if rootless; then
    env_put BRAGNAN_DOCKER_GID "$(docker_gid)"
    socket="$(docker_socket)"
    # From the manager, whose copy of the socket has the usual name, the path is not known.
    [ "$socket" = /var/run/docker.sock ] || env_put BRAGNAN_DOCKER_SOCKET "$socket"
  else
    env_default BRAGNAN_DOCKER_GID "$(docker_gid)"
  fi
}
image_prefix() { # what comes before bragnan-… in the images' names
  local server="${SERVER_CHOSEN:-$(env_get BRAGNAN_SERVER_IMAGE)}"
  case "$server" in */*) printf '%s/' "${server%/*}" ;; esac
}

sandbox() { # fresh: 1 on a first install, which may ask
  local fresh="$1" on=0 runtime prefix image current
  if [ "$SANDBOX" = 1 ] || has_profile sandbox; then on=1; fi
  # Part of a first install, like everything the assistant needs: it only asks on a terminal.
  if [ "$on" = 0 ] && [ "$fresh" = 1 ] && [ "$SANDBOX" = 0 ]; then
    on=1
    if can_ask; then
      step "The code sandbox"
      say "  Bragnan can run the programs it writes (calculations, file conversions, its own apps) in"
      say "  throwaway containers without network, under gVisor. It needs about 1 GB of disk."
      confirm_yes "  Turn it on?" || on=0
    fi
  fi
  [ "$on" = 1 ] || return 0
  if ! containers_here; then
    step "The code sandbox"
    warn "the code sandbox stays off: its programs run in containers, which need Podman. Later: $DIR/install.sh component add sandbox --install-deps"
    return 0
  fi
  SANDBOX_ON=1
  step "The code sandbox"
  runtime="$(env_get BRAGNAN_SANDBOX_RUNTIME)"
  if [ "$NO_GVISOR" = 1 ]; then
    runtime=runc
    warn "without gVisor (--no-gvisor), programs share this server's kernel"
  elif install_gvisor; then
    runtime=runsc
  elif [ "$DRY" = 1 ]; then
    runtime=runsc
  elif [ "$runtime" = runc ]; then
    warn "gVisor is not installed: programs share this server's kernel, as chosen before (BRAGNAN_SANDBOX_RUNTIME=runc)"
  elif has_profile sandbox && { [ "$runtime" = runsc ] || gvisor_ready; }; then
    # Never without the isolation that was chosen: the sandbox stays off by itself, and Health says why.
    runtime=runsc
    warn "the code sandbox starts no program: $GVISOR_WHY"
    say "    What to do: docs/operations/sandbox.md, When nothing starts"
  elif has_profile sandbox; then
    # An install from before gVisor was required: it keeps running, and says so.
    runtime=runc
    warn "gVisor is not installed, so programs keep sharing this server's kernel. Install it: $DIR/install.sh install --sandbox"
  else
    warn "the code sandbox stays off, because gVisor does not work here: $GVISOR_WHY"
    gvisor_by_hand "$DIR/install.sh component add sandbox --install-deps"
    return 0
  fi
  prefix="$(image_prefix)"
  image="${prefix}bragnan-sandbox-runtime"
  current="$(env_get BRAGNAN_SANDBOX_IMAGE)"
  # The runtime image follows the release, unless .env names another one.
  case "$current" in "" | "$image":*) env_put BRAGNAN_SANDBOX_IMAGE "$image:$VERSION_CHOSEN" ;; esac
  # The app build image (about 1.2 GB) is only named: the sandbox downloads it when an
  # administrator turns apps in Rust on, and removes it when they turn them off (ADR-0045).
  image="${prefix}bragnan-sandbox-build"
  current="$(env_get BRAGNAN_SANDBOX_BUILD_IMAGE)"
  case "$current" in "" | "$image":*) env_put BRAGNAN_SANDBOX_BUILD_IMAGE "$image:$VERSION_CHOSEN" ;; esac
  # So is the browser image (about 1.7 GB), for when they turn the browser on (ADR-0091). The images of the other
  # browsers have its name and a suffix (ADR-0153).
  image="${prefix}bragnan-sandbox-browser"
  current="$(env_get BRAGNAN_SANDBOX_BROWSER_IMAGE)"
  case "$current" in "" | "$image":*) env_put BRAGNAN_SANDBOX_BROWSER_IMAGE "$image:$VERSION_CHOSEN" ;; esac
  # And the workshop image (about 300 MB to download), for when they turn the workshop on (ADR-0090).
  image="${prefix}bragnan-sandbox-workshop"
  current="$(env_get BRAGNAN_SANDBOX_WORKSHOP_IMAGE)"
  case "$current" in "" | "$image":*) env_put BRAGNAN_SANDBOX_WORKSHOP_IMAGE "$image:$VERSION_CHOSEN" ;; esac
  # Internet access stays off until an administrator turns it on in the app, where they also choose
  # the sites; the controller's own list only has to leave them that choice (ADR-0091).
  env_default BRAGNAN_SANDBOX_EGRESS_ALLOW '*'
  env_put BRAGNAN_SANDBOX_RUNTIME "$runtime"
  if on_podman; then
    if [ "$runtime" = runsc ]; then
      env_put BRAGNAN_SANDBOX_ENGINE_SOCKET "$SANDBOX_ENGINE_SOCKET"
    else
      env_put BRAGNAN_SANDBOX_ENGINE_SOCKET ""
    fi
  fi
  env_put BRAGNAN_SANDBOX_URL http://sandbox:8095
  env_put BRAGNAN_SANDBOX_TOKEN_FILE /run/secrets/bragnan/sandbox.token
  engine_socket
  add_profile sandbox
  if [ "$DRY" = 1 ]; then
    info "would create secrets/sandbox.token: random, readable by the server only"
    return 0
  fi
  service_token sandbox
  if [ "$runtime" = runsc ]; then ok "code sandbox on, with gVisor"; else ok "code sandbox on, without gVisor"; fi
}

# ---------------------------------------------------------------------------------------------
# The manager (docs/operations/manager.md, ADR-0063): runs this script for an administrator

manager() {
  local choice user
  choice="$(env_get BRAGNAN_MANAGER)"
  case "$MANAGER" in 1) choice=on ;; -1) choice=off ;; esac
  choice="${choice:-on}"
  if [ "$choice" = off ]; then
    env_put BRAGNAN_MANAGER off
    env_put BRAGNAN_MANAGER_URL ""
    has_profile manager || return 0
    drop_profile manager
    [ "$DRY" = 1 ] || dc --profile manager rm -sf manager >/dev/null 2>&1 || true
    ok "the manager is off: update, back up and add parts with $DIR/install.sh"
    return 0
  fi
  step "The manager (buttons for updates, backups and optional parts)"
  # It works as the person who owns this folder, so the files it writes stay theirs. Rootless
  # Docker maps that person to root inside the container.
  if rootless; then
    user=0:0
  elif [ -d "$DIR" ]; then
    user="$(stat -c %u:%g "$DIR")"
  else
    user="$(id -u):$(id -g)"
  fi
  env_put BRAGNAN_MANAGER on
  env_put BRAGNAN_INSTALL_DIR "$DIR"
  env_put BRAGNAN_MANAGER_USER "$user"
  env_default BRAGNAN_MANAGER_IMAGE "$(image_prefix)bragnan-manager"
  engine_socket
  env_put BRAGNAN_MANAGER_URL http://manager:8097
  env_put BRAGNAN_MANAGER_TOKEN_FILE /run/secrets/bragnan/manager.token
  add_profile manager
  [ "$DRY" = 1 ] && return 0
  # The server reads its copy as its own user, the manager reads the other as this folder's owner.
  if [ ! -s "$DIR/secrets/manager.token" ] || [ ! -s "$DIR/manager/token" ]; then
    ensure_db_image
    mkdir -p "$DIR/manager"
    chmod 700 "$DIR/manager"
    random_hex >"$DIR/manager/token"
    chmod 600 "$DIR/manager/token"
    helper -v "$DIR/secrets:/s" -v "$DIR/manager:/m:ro" --entrypoint sh "$PG_IMAGE" -c \
      "cp /m/token /s/manager.token && chown $MASTER_KEY_UID:$MASTER_KEY_UID /s/manager.token && chmod 600 /s/manager.token"
  fi
  ok "administrators can update and back up from Bragnan (--no-manager leaves this out)"
}

# ---------------------------------------------------------------------------------------------
# Optional parts

antivirus_on() {
  add_profile antivirus
  env_put BRAGNAN_CLAMAV_ADDR antivirus:3310
}
voice_on() {
  add_profile voice
  env_default BRAGNAN_VOICE_IMAGE "$(image_prefix)bragnan-voice"
  env_put BRAGNAN_VOICE_URL http://voice:8096
  env_put BRAGNAN_VOICE_TOKEN_FILE /run/secrets/bragnan/voice.token
  [ "$DRY" = 1 ] || service_token voice
}

# The tunnels of the ways out (ADR-0137): each person, or an administrator for everyone, then sets theirs up
# in the app.
tunnels_on() {
  add_profile tunnels
  env_default BRAGNAN_TUNNELS_IMAGE "$(image_prefix)bragnan-tunnels"
  env_put BRAGNAN_TUNNELS_URL http://tunnels:8098
  env_put BRAGNAN_TUNNELS_TOKEN_FILE /run/secrets/bragnan/tunnels.token
  [ "$DRY" = 1 ] || service_token tunnels
}

# Models that run on this server (ADR-0087). The image for NVIDIA cards follows this installer, like
# the other one follows compose.yml; a card is used when Docker has NVIDIA's runtime.
NVIDIA_MODELS_IMAGE_12="localai/localai:v5.3.0-gpu-nvidia-cuda-12@sha256:869debc49d324b910ddd4b3d56540c4daa9218252a353418599633e06c5c4e1b"
NVIDIA_MODELS_IMAGE_13="localai/localai:v5.3.0-gpu-nvidia-cuda-13@sha256:8085211fd76c9d40da0b475959d7de5d4e5c11598674bdc527af0f43a4a11c7a"
nvidia_cuda() { # the CUDA version of the driver (12, 13…), nothing without a card containers can use
  grep -q '"nvidia"' <<<"$(docker info --format '{{json .Runtimes}}' 2>/dev/null || true)" || return 0
  # Asked from a container: the manager runs this script in one, where the driver's tools are not.
  ensure_db_image
  docker run --rm --network none --runtime nvidia -e NVIDIA_VISIBLE_DEVICES=all -e NVIDIA_DRIVER_CAPABILITIES=utility \
    --entrypoint nvidia-smi "$PG_IMAGE" 2>/dev/null |
    sed -n 's/.*CUDA[A-Za-z ]*Version: *\([0-9][0-9]*\).*/\1/p' | head -n 1 || true
}
models_on() {
  local cuda mem_kb
  add_profile models
  env_put BRAGNAN_LOCAL_MODELS_URL http://models:8080
  env_put BRAGNAN_LOCAL_MODELS_TOKEN_FILE /run/secrets/bragnan/models.token
  # An image of somebody's own (another card, a mirror) stays.
  case "$(env_get BRAGNAN_LOCAL_MODELS_IMAGE)" in
    "" | localai/localai:*-gpu-nvidia-cuda-1[23]@*)
      cuda="$([ "$DRY" = 1 ] || nvidia_cuda)"
      if [ "${cuda:-0}" -ge 13 ]; then
        env_put BRAGNAN_LOCAL_MODELS_IMAGE "$NVIDIA_MODELS_IMAGE_13"
      elif [ "${cuda:-0}" -ge 12 ]; then
        env_put BRAGNAN_LOCAL_MODELS_IMAGE "$NVIDIA_MODELS_IMAGE_12"
      fi
      if [ "${cuda:-0}" -ge 12 ]; then
        env_put BRAGNAN_LOCAL_MODELS_RUNTIME nvidia
        ok "models will use the NVIDIA card of this server"
      elif have nvidia-smi; then
        warn "this server has an NVIDIA card that containers cannot use yet: install NVIDIA's container toolkit (https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html), then run this again"
      fi
      ;;
  esac
  # Three quarters of the memory: the database and the rest of the server keep theirs.
  mem_kb="$(awk '/^MemTotal:/ { print $2 }' /proc/meminfo 2>/dev/null || echo 0)"
  [ "${mem_kb:-0}" -eq 0 ] || env_default BRAGNAN_LOCAL_MODELS_MEMORY "$((mem_kb * 3 / 4 / 1024))m"
  [ "$DRY" = 1 ] || service_token models
}
models() { # fresh: 1 on a first install, which may ask
  local on=0
  if [ "$LOCAL_MODELS" = 1 ] || has_profile models; then on=1; fi
  if [ "$on" = 0 ] && [ "$1" = 1 ] && [ "$LOCAL_MODELS" = 0 ] && can_ask; then
    step "Models that run on this server"
    say "  Bragnan works with the models of the provider you connect. It can also download models and"
    say "  run them here, so that nothing leaves this server: text, images, sound and video. They need"
    say "  memory and disk (several GB each), and a graphics card for the large ones. Most people do"
    say "  not need this; an administrator can install it later with a button."
    ! confirm "  Install it now?" || on=1
  fi
  [ "$on" = 1 ] || return 0
  step "Models that run on this server"
  models_on
  ok "on: choose the models to download in Administration, Local models"
}

# Relaynest (ADR-0074): addresses on the instance's own domain, driven by Bragnan through
# SearXNG, for web search without a key (ADR-0099). Its secret signs nothing a person sees, but it
# refuses to start without one. The assistant uses it at once, unless another service was chosen here
# or in Administration → Connected services → Search on the web.
search_on() {
  add_profile search
  env_put BRAGNAN_SEARCH_URL http://search:8080
  env_default BRAGNAN_WEB_SEARCH searxng
  env_default BRAGNAN_SEARXNG_SECRET "$(random_hex)"
}

search_off() {
  env_put BRAGNAN_SEARCH_URL ""
  # Another SearXNG, at an address of its own, stays in use.
  if [ "$(env_get BRAGNAN_WEB_SEARCH)" = searxng ] && [ -z "$(env_get BRAGNAN_SEARXNG_URL)" ]; then
    env_put BRAGNAN_WEB_SEARCH ""
  fi
}
search() { # fresh: 1 on a first install, which may ask
  local on=0
  if [ "$SEARCH" = 1 ] || has_profile search; then on=1; fi
  # Nobody to ask, on a first install: it needs no account and keeps the assistant from being blind.
  if [ "$on" = 0 ] && [ "$1" = 1 ] && [ "$SEARCH" = 0 ] && [ "$YES" = 1 ]; then on=1; fi
  if [ "$on" = 0 ] && [ "$1" = 1 ] && [ "$SEARCH" = 0 ] && can_ask; then
    step "Search on the web"
    say "  To look things up, the assistant needs a search engine. SearXNG is one that runs here, without"
    say "  an account or a key, in about 100 MB of memory; it asks other search engines, which see the"
    say "  address of this server. A service with a key can be chosen instead, or later, in"
    say "  Administration, Connected services."
    ! confirm_yes "  Install it now?" || on=1
  fi
  [ "$on" = 1 ] || return 0
  if ! containers_here; then
    step "Search on the web"
    warn "SearXNG stays off: it runs in a container, which needs Podman. A service with a key works without, in Administration, Connected services"
    return 0
  fi
  step "Search on the web"
  search_on
  if [ "$(env_get BRAGNAN_WEB_SEARCH)" = searxng ]; then
    ok "on: the assistant searches with SearXNG, unless another service is chosen in Bragnan"
  else
    ok "SearXNG is on; the assistant searches with another service, chosen in .env"
  fi
}

# The model that finds memories, topics and documents by meaning (ADR-0062). Only the first account
# reads this, and the worker downloads the model then; afterwards it is in Administration, Memory search.
memory_search() { # fresh: 1 on a first install, which may ask
  if [ "$1" = 0 ]; then
    [ "$MEMORY_SEARCH" != 1 ] ||
      warn "--memory-search is for a first install: install a model in Administration, Memory search"
    return 0
  fi
  if [ "$MEMORY_SEARCH" = 0 ] && can_ask; then
    step "Search in memories and files"
    say "  The assistant finds what it remembers by its words. With a small model that runs here, it also"
    say "  finds it by meaning: \"my landlord\" finds \"the owner of the flat\". It is a download of about"
    say "  118 MB from huggingface.co and needs about 820 MB of memory while in use; nothing leaves this"
    say "  server. It can be installed or removed later in Administration, Memory search."
    ! confirm_yes "  Install it?" || MEMORY_SEARCH=1
  fi
  [ "$MEMORY_SEARCH" = 1 ] || return 0
  env_put BRAGNAN_INSTALL_MEMORY_SEARCH on
  info "the model of memory search is downloaded in the background after the first account"
}

# The count of installations (ADR-0125): a random number made for it only and the version, once a week and
# after each update. The answer is where Administration, Updates starts from. An installation that was never asked sends nothing.
count_installs() { # fresh: 1 on a first install, which may ask
  case "$COUNT" in
    1) env_put BRAGNAN_INSTALL_COUNT on ;;
    -1) env_put BRAGNAN_INSTALL_COUNT off ;;
    *)
      # Already answered, or an update: nobody is counted without having been told.
      if [ "$1" = 0 ] || [ -n "$(env_get BRAGNAN_INSTALL_COUNT)" ]; then return 0; fi
      if [ "$YES" = 1 ] || can_ask; then step "The count of installations"; else return 0; fi
      say "  Once a week and after each update, Bragnan can send two things to the people who make it:"
      say "  a random number made for this only, and its version. They learn how many installations there are"
      say "  and which versions still run; nothing about you, this server or what you do, and they keep no address."
      if confirm_yes "  Count this one?"; then env_put BRAGNAN_INSTALL_COUNT on; else env_put BRAGNAN_INSTALL_COUNT off; fi
      ;;
  esac
  if [ "$(env_get BRAGNAN_INSTALL_COUNT)" = off ]; then
    ok "not counted: nothing is sent"
  else
    ok "counted; --no-count, or Administration, Updates, stops it"
  fi
}

# signal-cli, the Signal account the assistant speaks as (ADR-0104). Its API has no password and
# stays on the internal network. An administrator then sets Signal up in Administration →
# Connected services, and links it to a phone there.
signal_on() {
  add_profile signal
  env_put BRAGNAN_SIGNAL_URL http://signal:8080
}

# Relaynest's API, without its web interface. Its secrets live in relaynest/, readable by its own
# user (1000) only (the folder can be crossed, not listed, so this script sees that they exist);
# Bragnan's copy of the API token is secrets/relaynest.token.
random_alnum() { head -c 2000 /dev/urandom | LC_ALL=C tr -dc 'A-Za-z0-9' | cut -c "1-$1"; }
relaynest_on() {
  add_profile relaynest
  env_put BRAGNAN_RELAYNEST_URL http://relaynest-api:3333
  env_put BRAGNAN_RELAYNEST_TOKEN_FILE /run/secrets/bragnan/relaynest.token
  [ "$DRY" = 1 ] && return 0
  [ -n "$(env_get RELAYNEST_DB_PASSWORD)" ] || env_put RELAYNEST_DB_PASSWORD "$(random_hex)"
  if [ -s "$DIR/secrets/relaynest.token" ] && [ -s "$DIR/relaynest/token" ] && [ -s "$DIR/relaynest/relaynest.env" ]; then
    return 0
  fi
  ensure_db_image
  mkdir -p "$DIR/relaynest"
  chmod 700 "$DIR/relaynest"
  if [ ! -s "$DIR/relaynest/relaynest.env" ]; then
    {
      echo "# Relaynest's own secrets, generated by install.sh. Back them up with the install."
      echo "RELAYNEST_MASTER_KEY=$(head -c 32 /dev/urandom | base64 | tr -d '\n')"
      echo "APP_KEY=$(random_hex)$(random_hex)"
      echo "INTERNAL_API_TOKEN=$(random_hex)$(random_hex)"
    } >"$DIR/relaynest/relaynest.env"
  fi
  [ -s "$DIR/relaynest/token" ] || printf 'rn_%s_%s\n' "$(random_alnum 10)" "$(random_alnum 40)" >"$DIR/relaynest/token"
  cp "$DIR/relaynest/token" "$DIR/secrets/relaynest.token"
  chmod 600 "$DIR/relaynest/relaynest.env" "$DIR/relaynest/token" "$DIR/secrets/relaynest.token"
  helper -v "$DIR/secrets:/s" -v "$DIR/relaynest:/r" --entrypoint sh "$PG_IMAGE" -c \
    "chown $MASTER_KEY_UID:$MASTER_KEY_UID /s/relaynest.token && chown -R 1000:1000 /r && chmod 711 /r"
}

# The services of an optional part.
services_of() {
  case "$1" in
    relaynest) echo relaynest-api relaynest-worker relaynest-postgres relaynest-redis ;;
    *) echo "$1" ;;
  esac
}

cmd_component() {
  need_installed
  STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
  VERSION_CHOSEN="$(env_get BRAGNAN_VERSION)"
  SERVER_CHOSEN="$(env_get BRAGNAN_SERVER_IMAGE)"
  [ "$DRY" = 1 ] || cp -p "$ENV_FILE" "$ENV_FILE.before-$STAMP"
  if [ "$COMPONENT_ACTION" = remove ]; then
    step "Removing $COMPONENT"
    case "$COMPONENT" in
      antivirus) env_put BRAGNAN_CLAMAV_ADDR "" ;;
      voice) env_put BRAGNAN_VOICE_URL "" ;;
      models) env_put BRAGNAN_LOCAL_MODELS_URL "" ;;
      sandbox) env_put BRAGNAN_SANDBOX_URL "" ;;
      relaynest) env_put BRAGNAN_RELAYNEST_URL "" ;;
      search) search_off ;;
      signal) env_put BRAGNAN_SIGNAL_URL "" ;;
      tunnels) env_put BRAGNAN_TUNNELS_URL "" ;;
    esac
    drop_profile "$COMPONENT"
    [ "$DRY" = 1 ] && return
    # shellcheck disable=SC2046
    dc --profile "$COMPONENT" rm -sf $(services_of "$COMPONENT") >/dev/null
    start "$(pull_policy missing)"
    if [ "$DELETE_MODELS" = 1 ]; then
      local v
      for v in local_models local_models_engines local_models_settings local_models_data; do
        docker volume rm "$(project)_$v" >/dev/null 2>&1 || warn "could not delete the volume $(project)_$v"
      done
      ok "$COMPONENT is off; the downloaded models are deleted"
    else
      ok "$COMPONENT is off; its data is kept"
    fi
  else
    step "Adding $COMPONENT"
    if without_containers && [ "$COMPONENT" != manager ]; then
      ensure_native
      containers_here || die "$COMPONENT runs in a container, which needs Podman: add --install-deps"
      if [ "$PROBLEMS" -gt 0 ]; then die "nothing was changed: $WRONG"; fi
    fi
    case "$COMPONENT" in
      antivirus) antivirus_on ;;
      voice) voice_on ;;
      models) models_on ;;
      relaynest) relaynest_on ;;
      search) search_on ;;
      signal) signal_on ;;
      tunnels) tunnels_on ;;
      sandbox)
        SANDBOX=1
        sandbox 0
        has_profile sandbox || [ "$DRY" = 1 ] || { rm -f "$ENV_FILE.before-$STAMP"; die "the code sandbox needs gVisor on this machine; Bragnan runs as before"; }
        ;;
    esac
    [ "$DRY" = 1 ] && return
    if ! bring_up "$(pull_policy missing)" 600; then
      warn "$COMPONENT does not start; turning it off again"
      # shellcheck disable=SC2046
      dc logs --no-color --tail 40 $(services_of "$COMPONENT") >&2 2>/dev/null || true
      # shellcheck disable=SC2046
      dc --profile "$COMPONENT" rm -sf $(services_of "$COMPONENT") >/dev/null 2>&1 || true
      cp -p "$ENV_FILE.before-$STAMP" "$ENV_FILE"
      bring_up missing 300 || true
      rm -f "$ENV_FILE.before-$STAMP"
      die "$COMPONENT could not be added; Bragnan runs as before"
    fi
    ok "$COMPONENT is on"
  fi
  rm -f "$ENV_FILE.before-$STAMP"
}

memory_of() { # service -> the variable that limits it, and the least it starts with, in MB
  case "$1" in
    api) echo BRAGNAN_API_MEMORY 256 ;;
    worker) echo BRAGNAN_WORKER_MEMORY 512 ;;
    web) echo BRAGNAN_WEB_MEMORY 256 ;;
    voice) echo BRAGNAN_VOICE_MEMORY 1024 ;;
    models) echo BRAGNAN_LOCAL_MODELS_MEMORY 1024 ;;
    antivirus) echo BRAGNAN_ANTIVIRUS_MEMORY 2048 ;;
    search) echo BRAGNAN_SEARCH_MEMORY 256 ;;
    signal) echo BRAGNAN_SIGNAL_MEMORY 384 ;;
    *) return 1 ;;
  esac
}

cmd_memory() {
  need_installed
  local name="$MEMORY_OF" of key least value="" mem_kb
  of="$(memory_of "$name")" || die "the services are: api, worker, web, voice, models, antivirus, search, signal"
  key="${of% *}" least="${of#* }"
  mem_kb="$(awk '/^MemTotal:/ { print $2 }' /proc/meminfo 2>/dev/null || echo 0)"
  if [ "$MEMORY_MB" = default ]; then
    [ "$name" != models ] || [ "${mem_kb:-0}" -eq 0 ] || value="$((mem_kb * 3 / 4 / 1024))m"
  else
    [[ "$MEMORY_MB" =~ ^[1-9][0-9]{0,6}$ ]] || die "the memory is a number of megabytes, or default"
    [ "$MEMORY_MB" -ge "$least" ] || die "$name needs at least $least MB"
    [ "${mem_kb:-0}" -eq 0 ] || [ "$MEMORY_MB" -le "$((mem_kb / 1024))" ] ||
      die "this server has $((mem_kb / 1024)) MB of memory"
    value="${MEMORY_MB}m"
  fi
  if [ "$(env_get "$key")" = "$value" ]; then
    ok "nothing to change"
    return
  fi
  STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
  step "Changing the memory of $name"
  [ "$DRY" = 1 ] || cp -p "$ENV_FILE" "$ENV_FILE.before-$STAMP"
  env_put "$key" "$value"
  [ "$DRY" = 1 ] && return
  case "$name" in
    api | worker | web) ;;
    *)
      if ! has_profile "$name"; then
        rm -f "$ENV_FILE.before-$STAMP"
        ok "$name is not installed: this counts once it is"
        return
      fi
      ;;
  esac
  # The API and the worker hold what is under way.
  case "$name" in api | worker) quiet_down restart ;; esac
  step "Starting Bragnan"
  if ! restart_alone "$name"; then
    warn "$name does not run with that much memory; going back"
    dc logs --no-color --tail 40 "$name" >&2 2>/dev/null || true
    cp -p "$ENV_FILE.before-$STAMP" "$ENV_FILE"
    restart_alone "$name" || true
    rm -f "$ENV_FILE.before-$STAMP"
    die "$name does not run with that much memory; it has what it had before"
  fi
  rm -f "$ENV_FILE.before-$STAMP"
  ok "$name runs with its new limit"
}

restart_alone() { # service: made again with its new settings, the others left alone
  dc up -d --no-deps --quiet-pull --pull missing "$1" || return 1
  # The antivirus reads its whole list first, and the models' engine may be large.
  case "$1" in antivirus | models) wait_healthy 600 "$1" ;; *) wait_healthy 240 "$1" ;; esac || return 1
  sleep 5
  wait_healthy 30 "$1"
}

# A host name as Bragnan stores it (ADR-0075): lower-case ASCII (internationalized names in
# punycode), at least two labels, no address, no wildcard, no final dot. Nothing else reaches .env.
valid_host() {
  local h="$1"
  [ "${#h}" -le 253 ] || return 1
  [[ "$h" =~ ^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] || return 1
  [[ ! "$h" =~ \.[0-9]+$ ]]
}

cmd_main_domain() {
  need_installed
  valid_host "$MAIN_DOMAIN" || die "$MAIN_DOMAIN is not a host name (lower-case, like bragnan.example.org)"
  local before url tls=0
  before="$(env_get BRAGNAN_PUBLIC_URL)"
  url="https://$MAIN_DOMAIN"
  case "$(env_get BRAGNAN_WAY_IN)" in
    tailscale*) die "people reach Bragnan through Tailscale, which gives the address by itself. Another domain needs another way: install.sh way-in off, or way-in cloudflare --domain $MAIN_DOMAIN" ;;
  esac
  if [ "$before" = "$url" ]; then
    ok "$MAIN_DOMAIN is already the main domain"
    return
  fi
  has_profile tls && tls=1
  STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
  step "Making $MAIN_DOMAIN the main domain"
  [ "$tls" = 0 ] || check_dns "$MAIN_DOMAIN"
  [ "$DRY" = 1 ] || cp -p "$ENV_FILE" "$ENV_FILE.before-$STAMP"
  env_put BRAGNAN_PUBLIC_URL "$url"
  [ "$tls" = 0 ] || env_put BRAGNAN_DOMAIN "$MAIN_DOMAIN"
  [ "$DRY" = 1 ] && return
  # Compose recreates the services whose settings changed: the API, the worker, Caddy, Relaynest.
  if ! bring_up "$(pull_policy missing)" 300; then
    warn "Bragnan does not start with $MAIN_DOMAIN; going back to $before"
    cp -p "$ENV_FILE.before-$STAMP" "$ENV_FILE"
    bring_up missing 300 || true
    rm -f "$ENV_FILE.before-$STAMP"
    die "$MAIN_DOMAIN could not be made the main domain; Bragnan runs at $before as before"
  fi
  rm -f "$ENV_FILE.before-$STAMP"
  ok "Bragnan answers at $url"
  if [ "$(env_get BRAGNAN_WAY_IN)" = cloudflare ]; then
    info "your Cloudflare tunnel needs a route for $MAIN_DOMAIN to $WAY_TARGET"
  elif [ "$tls" = 0 ]; then
    info "your reverse proxy must send $MAIN_DOMAIN to 127.0.0.1:$(env_get BRAGNAN_HTTP_PORT)"
  fi
}

# ---------------------------------------------------------------------------------------------
# A way in without an open port (docs/operations/way-in.md, ADR-0210): Tailscale or a Cloudflare tunnel. A small
# service calls out and people come back through that call, so a router lets them in with nothing to change there.

WAY_TARGET=http://web:3000 # the web app, as the other services of the install reach it
WAY_NAME="" WAY_EXPIRES="" # what Tailscale gave

# Runs once in Tailscale's own image: signs this machine in and says what it serves. Both are then kept in its folder,
# the key is not. What people read goes to their screen; the last lines are its name, and the day its sign-in ends.
# shellcheck disable=SC2016 # expanded in the container
TAILSCALE_SIGN_IN='
set -eu
tailscaled --tun=userspace-networking --statedir=/state --socket=/tmp/t.sock >/tmp/log 2>&1 &
i=0
until [ -S /tmp/t.sock ] || [ "$i" -ge 50 ]; do sleep 0.2; i=$((i + 1)); done
t() { tailscale --socket=/tmp/t.sock "$@"; }
umask 077
IFS= read -r key || key=""
if [ -n "$key" ]; then
  printf %s "$key" >/tmp/key
  t up --timeout=60s --hostname="$NAME" --auth-key=file:/tmp/key >&2
  rm -f /tmp/key
else
  t up --timeout=600s --hostname="$NAME" >&2
fi
t serve reset >&2
timeout 600 tailscale --socket=/tmp/t.sock "$HOW" --bg --yes "$TARGET" >&2
t status --json --peers=false | sed -n "s/^ *\"DNSName\": \"\(.*\)\.\",*$/name \1/p; s/^ *\"KeyExpiry\": \"\([0-9-]*\)T.*/expires \1/p"
'

# shellcheck disable=SC2329 # called by the name of the way in
way_in_image() { # service -> its image
  sed -n "/^  $1:\$/,/^\$/s/^    image: //p" "$DIR/compose.yml" | head -n 1
}

# The key or the token, from a file or typed: never on the command line, where other programs of the machine see it.
WAY_KEY=""
# shellcheck disable=SC2329 # called by the name of the way in
way_in_key() { # question
  WAY_KEY=""
  if [ -n "$WAY_KEY_FILE" ]; then
    [ -r "$WAY_KEY_FILE" ] || die "cannot read $WAY_KEY_FILE"
    WAY_KEY="$(cat "$WAY_KEY_FILE")"
  elif can_ask; then
    printf '%s' "$1" >/dev/tty
    IFS= read -r -s WAY_KEY </dev/tty || WAY_KEY=""
    printf '\n' >/dev/tty
  fi
}

# What Tailscale says goes on to the screen; a link to open is also told to the program that follows.
# shellcheck disable=SC2329 # called by way_in_tailscale
way_in_links() {
  local line
  while IFS= read -r line; do
    printf '%s\n' "$line" >&2
    [[ "$line" =~ https://login\.tailscale\.com/[^[:space:]]+ ]] && tell link "${BASH_REMATCH[0]}" >&3
  done
  return 0
}

# shellcheck disable=SC2329 # called by the name of the way in
way_in_tailscale() { # signs in, sets WAY_NAME and WAY_EXPIRES; 1 when it could not
  local image said how=serve
  [ "$WAY_PUBLIC" = 0 ] || how=funnel
  [[ "${MACHINE_NAME:=bragnan}" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]] || die "--name is one word: lowercase letters, digits and dashes"
  if [ "$DRY" = 1 ]; then
    info "would sign this machine in to Tailscale as $MACHINE_NAME, and serve Bragnan there"
    WAY_NAME="$MACHINE_NAME.example.ts.net"
    return 0
  fi
  say "  Bragnan becomes a machine of your Tailscale, with an address of its own. Its name can be seen by"
  say "  anyone, in the public list of certificates; what it serves cannot."
  say "  A key signs it in at once: https://login.tailscale.com/admin/settings/keys (one use is enough;"
  say "  it is not kept). Without one, a link comes here to open in a browser."
  way_in_key "  Key (hidden while you type), or Enter for a link: "
  WAY_KEY="${WAY_KEY//[[:space:]]/}"
  [ -n "$WAY_KEY" ] || can_ask || [ "$PROGRESS" = 1 ] || die "no terminal to show the sign-in link: give --key-file"
  [ -z "$WAY_KEY" ] || [[ "$WAY_KEY" =~ ^tskey-[A-Za-z0-9_-]+$ ]] || { warn "that is not a key of Tailscale: they begin with tskey-"; return 1; }
  image="$(full_image "$(way_in_image way-in-tailscale)")"
  docker image inspect "$image" >/dev/null 2>&1 || docker pull -q "$image" >/dev/null || { warn "Tailscale's image could not be downloaded"; return 1; }
  # Two programs never write in its folder at once.
  dc --profile way-in-tailscale stop way-in-tailscale >/dev/null 2>&1 || true
  mkdir -p "$DIR/way-in/tailscale"
  helper -v "$DIR/way-in/tailscale:/s" --entrypoint sh "$PG_IMAGE" -c "chown $MASTER_KEY_UID:$MASTER_KEY_UID /s && chmod 700 /s"
  if ! { said="$(printf '%s\n' "$WAY_KEY" | docker run --rm -i --read-only --tmpfs /tmp --cap-drop ALL \
    --security-opt no-new-privileges --memory 256m --user "$MASTER_KEY_UID:$MASTER_KEY_UID" \
    -v "$DIR/way-in/tailscale:/state" -e "NAME=$MACHINE_NAME" -e "HOW=$how" -e "TARGET=$WAY_TARGET" \
    -e TS_NO_LOGS_NO_SUPPORT=true --entrypoint sh "$image" -c "$TAILSCALE_SIGN_IN" 2> >(way_in_links))"; } 3>&1; then
    WAY_KEY=""
    warn "Tailscale did not sign this machine in, or did not let it serve an https address (what it said is above)"
    return 1
  fi
  WAY_KEY=""
  WAY_NAME="$(sed -n 's/^name //p' <<<"$said" | head -n 1)"
  WAY_EXPIRES="$(sed -n 's/^expires //p' <<<"$said" | head -n 1)"
  valid_host "$WAY_NAME" || { warn "Tailscale gave this machine no name: turn MagicDNS on at https://login.tailscale.com/admin/dns"; return 1; }
  ok "signed in to Tailscale as $WAY_NAME"
}

# shellcheck disable=SC2329 # called by the name of the way in
way_in_cloudflare() { # keeps the token of the tunnel; 1 when there is none that fits
  if [ -z "$WAY_DOMAIN" ]; then
    can_ask || die "which address? Give --domain NAME, a domain of your Cloudflare account"
    ask "  Address for Bragnan, on a domain you have at Cloudflare (e.g. bragnan.example.org)" ""
    WAY_DOMAIN="${REPLY,,}"
  fi
  WAY_DOMAIN="${WAY_DOMAIN#https://}"
  WAY_DOMAIN="${WAY_DOMAIN%/}"
  valid_host "$WAY_DOMAIN" || { warn "that is not a domain name: ${WAY_DOMAIN:-nothing was given}"; return 1; }
  WAY_NAME="$WAY_DOMAIN" WAY_EXPIRES=""
  if [ "$DRY" = 1 ]; then
    info "would keep the token of the tunnel in way-in/cloudflare, readable by its service only"
    return 0
  fi
  say "  At https://dash.cloudflare.com, in Networking, Tunnels:"
  say "    1. create a tunnel. The command it shows holds its token: paste it below, whole or not;"
  say "    2. in its routes, add a published application: $WAY_DOMAIN, to the service $WAY_TARGET"
  say "  Cloudflare opens what goes through, to serve it: it could read it."
  way_in_key "  Token of the tunnel (hidden while you type): "
  # The dashboard shows it at the end of a command.
  WAY_KEY="$(grep -oE 'eyJ[A-Za-z0-9+/=_-]{40,}' <<<"$WAY_KEY" | tail -n 1 || true)"
  [ -n "$WAY_KEY" ] || { warn "there is no token of a tunnel there: it begins with eyJ"; return 1; }
  mkdir -p "$DIR/way-in"
  printf '%s\n' "$WAY_KEY" | helper -i -v "$DIR/way-in:/w" --entrypoint sh "$PG_IMAGE" -c \
    "umask 077 && mkdir -p /w/cloudflare && cat >/w/cloudflare/token && chown -R $MASTER_KEY_UID:$MASTER_KEY_UID /w/cloudflare" ||
    { warn "the token could not be written in $DIR/way-in"; return 1; }
  WAY_KEY=""
}

# In .env: the service, and the address it gives.
way_in_set() {
  local kind="$WAY_IN" now
  [ "$WAY_PUBLIC" = 0 ] || kind=tailscale-public
  now="$(env_get BRAGNAN_PUBLIC_URL)"
  # Where way-in off goes back to: not from one way in to another.
  [ -n "$(env_get BRAGNAN_WAY_IN)" ] || env_put BRAGNAN_WAY_IN_BEFORE "$now"
  drop_profile way-in-tailscale
  drop_profile way-in-cloudflare
  # Caddy's certificate and its two open ports are not needed any more.
  drop_profile tls
  add_profile "way-in-$WAY_IN"
  env_put BRAGNAN_WAY_IN "$kind"
  env_put BRAGNAN_PUBLIC_URL "https://$WAY_NAME"
}

way_in_answers() { # does its address answer, seen from here
  local i
  for i in $(seq 1 "$1"); do
    [ "$i" = 1 ] || sleep 3
    ! curl -fsS --max-time 10 "https://$WAY_NAME/healthz" >/dev/null 2>&1 || return 0
  done
  return 1
}

way_in_done() { # what is left to do, once it runs
  local kind
  kind="$(env_get BRAGNAN_WAY_IN)"
  case "$kind" in
    tailscale)
      ok "https://$WAY_NAME opens Bragnan on the devices signed in to your Tailscale, and only there"
      info "the Tailscale app has to be on: https://tailscale.com/download"
      ;;
    *)
      if way_in_answers 20; then
        ok "https://$WAY_NAME opens Bragnan, from anywhere"
      elif [ "$kind" = cloudflare ]; then
        warn "https://$WAY_NAME does not answer yet: in the tunnel's routes at Cloudflare, $WAY_NAME has to go to $WAY_TARGET ($(compose_words) logs way-in-cloudflare says what the tunnel does)"
      else
        warn "https://$WAY_NAME does not answer yet: a new address can take ten minutes to be known everywhere"
      fi
      ;;
  esac
  if [ -n "$WAY_EXPIRES" ]; then
    warn "Tailscale signs this machine out on $WAY_EXPIRES: to keep it in, open https://login.tailscale.com/admin/machines, then Disable key expiry in its menu"
  fi
}

way_in_says() { # how people reach Bragnan now
  local url
  url="$(env_get BRAGNAN_PUBLIC_URL)"
  case "$(env_get BRAGNAN_WAY_IN)" in
    tailscale) say "  Way in: Tailscale, for the devices signed in to it: $url" ;;
    tailscale-public) say "  Way in: Tailscale, for anyone who has the address: $url" ;;
    cloudflare) say "  Way in: a tunnel of Cloudflare, for anyone who has the address: $url" ;;
    *)
      say "  Way in: none, people reach this server at $url"
      return 0
      ;;
  esac
  case "$(env_get BRAGNAN_WAY_IN)" in
    tailscale*)
      grep -q '"BackendState": "Running"' <<<"$(dc exec -T way-in-tailscale tailscale --socket=/tmp/tailscaled.sock status --json --peers=false 2>/dev/null || true)" ||
        warn "Tailscale does not let this machine in, or does not answer: sign in again with $DIR/install.sh way-in $(env_get BRAGNAN_WAY_IN | sed 's/-/ --/')"
      ;;
    cloudflare)
      dc exec -T way-in-cloudflare cloudflared tunnel --metrics 127.0.0.1:20241 ready >/dev/null 2>&1 ||
        warn "the tunnel is not connected to Cloudflare: $(compose_words) logs way-in-cloudflare"
      ;;
  esac
}

# Nothing of a way in that is not used any more stays on this machine.
way_in_forget() { # tailscale or cloudflare
  if [ "$1" = tailscale ]; then
    dc --profile way-in-tailscale exec -T way-in-tailscale tailscale --socket=/tmp/tailscaled.sock logout >/dev/null 2>&1 || true
  fi
  dc --profile "way-in-$1" rm -sf "way-in-$1" >/dev/null 2>&1 || true
  [ ! -d "$DIR/way-in" ] || helper -v "$DIR/way-in:/w" --entrypoint rm "$PG_IMAGE" -rf "/w/$1"
}

cmd_way_in() {
  need_installed
  if [ -z "$WAY_IN" ]; then
    way_in_says
    return
  fi
  local before was back
  before="$(env_get BRAGNAN_PUBLIC_URL)"
  was="$(env_get BRAGNAN_WAY_IN)"
  was="${was%-public}"
  STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
  [ "$DRY" = 1 ] || ensure_db_image
  if [ "$WAY_IN" = off ]; then
    [ -n "$was" ] || { ok "there is no way in to turn off: people reach Bragnan at $before"; return; }
    back="$(env_get BRAGNAN_WAY_IN_BEFORE)"
    back="${back:-http://127.0.0.1:$(env_get BRAGNAN_HTTP_PORT)}"
    step "Closing the way in: Bragnan goes back to $back"
    confirm "People who use $before cannot reach it any more. Continue?" || [ "$DRY" = 1 ] || die "nothing was changed"
  else
    step "A way in without an open port: $WAY_IN"
    if ! "way_in_$WAY_IN"; then
      # The one there was before was stopped to sign in again.
      [ "$was" != tailscale ] || dc up -d way-in-tailscale >/dev/null 2>&1 || true
      die "Bragnan runs at $before as before"
    fi
    if [ "$before" != "https://$WAY_NAME" ]; then
      say "  The address of Bragnan becomes https://$WAY_NAME. People sign in again there, and passkeys and"
      say "  sign-in with other accounts (Google, Microsoft…) have to be set up again for it."
      if ! confirm "Continue?" && [ "$DRY" = 0 ]; then
        [ -n "$was" ] || way_in_forget "$WAY_IN"
        die "Bragnan runs at $before as before"
      fi
    fi
  fi

  [ "$DRY" = 1 ] || cp -p "$ENV_FILE" "$ENV_FILE.before-$STAMP"
  if [ "$WAY_IN" = off ]; then
    drop_profile "way-in-$was"
    env_put BRAGNAN_WAY_IN ""
    env_put BRAGNAN_WAY_IN_BEFORE ""
    env_put BRAGNAN_PUBLIC_URL "$back"
    if [ -n "$(env_get BRAGNAN_DOMAIN)" ] && [ "$back" = "https://$(env_get BRAGNAN_DOMAIN)" ]; then add_profile tls; fi
  else
    way_in_set
  fi
  [ "$DRY" = 0 ] || return 0
  if ! bring_up "$(pull_policy missing)" 300; then
    warn "Bragnan does not start this way; going back to $before"
    cp -p "$ENV_FILE.before-$STAMP" "$ENV_FILE"
    bring_up missing 300 || true
    rm -f "$ENV_FILE.before-$STAMP"
    die "nothing was changed: Bragnan runs at $before as before"
  fi
  rm -f "$ENV_FILE.before-$STAMP"
  if [ -n "$was" ] && [ "$was" != "$WAY_IN" ]; then way_in_forget "$was"; fi
  if [ "$WAY_IN" = off ]; then
    ok "Bragnan answers at $back"
    case "$was" in
      tailscale) info "it can be removed for good at https://login.tailscale.com/admin/machines" ;;
      cloudflare) info "the tunnel can be deleted for good at https://dash.cloudflare.com, in Networking, Tunnels" ;;
    esac
  else
    way_in_done
  fi
  tell address "$(env_get BRAGNAN_PUBLIC_URL)"
}

# Before a first install writes anything: what nobody could be asked for later.
way_in_ready() {
  [ -n "$WAY_IN" ] || return 0
  containers_here || die "--way-in $WAY_IN runs in a container, which needs Podman (--install-deps installs it)"
  can_ask || [ -n "$WAY_KEY_FILE" ] || die "--way-in $WAY_IN needs --key-file without a terminal"
  [ "$WAY_IN" != cloudflare ] || can_ask || [ -n "$WAY_DOMAIN" ] || die "--way-in cloudflare needs --domain without a terminal"
}

# On a first install, once its settings are written: a way in that cannot be had leaves a Bragnan that works here.
way_in() {
  [ -n "$WAY_IN" ] || return 0
  step "A way in without an open port: $WAY_IN"
  [ "$DRY" = 1 ] || ensure_db_image
  if "way_in_$WAY_IN"; then
    way_in_set
  else
    warn "Bragnan answers on this machine only for now. Afterwards: $DIR/install.sh way-in $WAY_IN"
    WAY_IN=""
  fi
}

# "/name state health" of containers, and of the services without one.
# The way in waits for Tailscale or Cloudflare: when they do not answer, Bragnan runs all the same.
# Only a container that has a check has a health: Podman says an empty one, not none, when the check is turned off,
# and 4.9 when there is none.
states_of() { # ids
  local id
  local -a containers=()
  for id in "$@"; do case "$id" in *.service) ;; *) containers+=("$id") ;; esac; done
  if without_containers; then dc health "$@"; fi
  [ "${#containers[@]}" -gt 0 ] || return 0
  docker inspect --format '{{.Name}} {{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}|{{json .Config.Healthcheck}}' "${containers[@]}" |
    sed -E '/\|\{"Test":\["CMD/! s/ [a-z]*\|.*/ none/; s/\|.*//' | grep -v -- '-way-in-' || true
}

# Every container running, and healthy when it has a health check (the worker has none, which
# `docker compose up --wait` treats as a failure).
wait_healthy() { # seconds [service...]
  local deadline=$((SECONDS + $1)) ids states bad
  shift
  while :; do
    ids="$(dc ps -aq "$@")"
    if [ -n "$ids" ]; then
      # shellcheck disable=SC2086
      states="$(states_of $ids)"
      bad="$(awk '$2 == "exited" || $2 == "dead" || $3 == "unhealthy" { sub(/^\//, "", $1); print $1 }' <<<"$states")"
      if [ -n "$bad" ] && [ "$SECONDS" -gt $((deadline - 240)) ]; then
        warn "not starting: $bad"
        return 1
      fi
      awk '$2 != "running" || ($3 != "healthy" && $3 != "none") { f = 1 } END { exit f }' <<<"$states" && return 0
    fi
    [ "$SECONDS" -lt "$deadline" ] || return 1
    sleep 3
  done
}

# Compose does not see that the text of a mounted file changed, and a running container keeps the copy it
# was created with: a new Caddyfile needs a new container.
reload_caddy() {
  has_profile tls || return 0
  dc exec -T caddy cat /etc/caddy/Caddyfile 2>/dev/null | cmp -s - "$DIR/Caddyfile" && return 0
  dc up -d --no-deps --force-recreate caddy >/dev/null 2>&1 || warn "Caddy did not take its new Caddyfile: $(compose_words) up -d --force-recreate caddy"
}

bring_up() { # pull policy, seconds: yes when every service runs, and still does a moment later
  step "Starting Bragnan"
  dc up -d --quiet-pull --pull "$1" --remove-orphans || return 1
  # A sandbox that turned itself off looks at the engine again when it starts: now that gVisor works.
  if [ "$GVISOR_NEW" = 1 ] && has_profile sandbox; then dc restart sandbox >/dev/null 2>&1 || true; fi
  reload_caddy
  wait_healthy "$2" || { dc ps -a >&2 || true; return 1; }
  # A service without a health check (the worker) counts as running the instant it starts.
  sleep 5
  wait_healthy 30 || { dc ps -a >&2 || true; return 1; }
  ok "all services are running and healthy"
}

start() { # pull policy
  if [ "$DRY" = 1 ]; then
    step "Starting Bragnan"
    run docker compose up -d --pull "$1"
    return
  fi
  # Before the wait: one part that fails must not keep the others from starting with the machine.
  start_with_the_machine "$(project)-containers" "label=com.docker.compose.project=$(project)"
  bring_up "$1" 300 || die "a service did not become healthy; see: $(logs_words)"
}

setup_link() { # prints the link, or says the instance is set up
  local out address
  if out="$(dc exec -T api bragnan admin bootstrap-token 2>&1)"; then
    say ""
    say "  ${B}Open this one-time link to create the first administrator:${N}"
    say ""
    address="$(grep -m 1 '/setup#token=' <<<"$out")"
    say "    $address"
    tell link "${address//[[:space:]]/}"
    say ""
    say "  $(grep -m 1 -o 'expires [^)]*' <<<"$out")."
    say "  A new link: $DIR/install.sh setup-link"
  elif grep -q "already set up" <<<"$out"; then
    ok "Bragnan is already set up: sign in at $(env_get BRAGNAN_PUBLIC_URL)"
  else
    printf '%s\n' "$out" >&2
    die "could not issue a setup link"
  fi
}

# ---------------------------------------------------------------------------------------------
# Backup and restore

db_say() { # sql: its answer, nothing when the database or the table is not there
  dc exec -T postgres psql -U postgres -d bragnan -tAqc "$1" 2>/dev/null
}

# Before Bragnan stops: workers end what they have in hand and take nothing more, and screens say
# why. A version older than this knows nothing of it, and simply stops.
WORK_WAIT=120
quiet_down() { # kind (update, restart, reboot) [version]
  [ "$DRY" = 0 ] || return 0
  local n version="${2:-}" since
  version="${version//[^A-Za-z0-9.+-]/}"
  db_say "INSERT INTO maintenance (kind, version, until)
            VALUES ('$1', nullif('$version', ''), now() + interval '30 minutes')
            ON CONFLICT (singleton) DO UPDATE SET kind = EXCLUDED.kind, version = EXCLUDED.version,
              started_at = now(), until = EXCLUDED.until" || return 0
  QUIET=1
  step "Letting what is under way finish"
  since=$SECONDS
  while n="$(db_say "SELECT count(*) FROM jobs WHERE status = 'running' AND lease_expires_at > now()")" &&
    [ "${n:-0}" != 0 ]; do
    if [ $((SECONDS - since)) -ge "$WORK_WAIT" ]; then
      info "$n still under way: it goes on once Bragnan is back"
      return 0
    fi
    sleep 2
  done
  ok "nothing is under way any more"
}

# shellcheck disable=SC2329 # called by cleanup, which the trap calls
quiet_over() {
  [ "$QUIET" = 1 ] || return 0
  QUIET=0
  db_say "DELETE FROM maintenance" || true
}

cmd_work() {
  need_installed
  if [ "$WORK_ACTION" = resume ]; then
    run db_say "DELETE FROM maintenance" || die "the database does not answer"
    ok "work goes on"
    return
  fi
  quiet_down reboot
  # It stays quiet after this script: the worker that starts next, or work resume, ends it.
  QUIET=0
}

# Terminals of this server in Bragnan (ADR-0263). The key is made and kept by the manager.
cmd_terminal() {
  need_installed
  # What an administrator's account can start runs this script from there: it must not be able to do this.
  [ -z "${BRAGNAN_MANAGER_DIR:-}" ] || die "run this command on the server itself"
  has_profile manager || die "terminals are opened by the manager, which this install does not have: $DIR/install.sh install --manager"
  if [ "$DRY" = 1 ]; then
    run docker compose exec manager bragnan-manager terminal "$TERMINAL_ACTION"
    return
  fi
  [ -n "$(dc ps -q manager 2>/dev/null)" ] || die "the manager is not running; see: $(logs_words)"
  if [ "$TERMINAL_ACTION" = off ]; then
    dc exec -T manager bragnan-manager terminal off || die "the manager could not forget the key"
    ok "no terminal can be opened from Bragnan any more"
    return
  fi
  if [ "$(dc exec -T manager bragnan-manager terminal state 2>/dev/null)" = on ]; then
    confirm "Terminals are allowed already. Make another key? The one in your authenticator app opens nothing any more." ||
      die "nothing was changed"
  fi
  step "Terminals of this server, from Bragnan"
  info "Scan this with an authenticator app, on a phone that stays with you:"
  dc exec -T manager bragnan-manager terminal on || die "the manager could not make a key (is it older than this script? $DIR/install.sh update)"
  ok "open one in Administration, Terminal, once \"Terminal of the server\" is on in Features"
}

cmd_restart() {
  need_installed
  step "Restarting $(project)"
  confirm "Restart Bragnan now? People wait for about a minute." || [ "$DRY" = 1 ] || die "nothing was changed"
  if [ "$DRY" = 1 ]; then
    run docker compose restart
    return
  fi
  quiet_down restart
  dc restart || die "a service did not restart; see: $(logs_words)"
  wait_healthy 300 || die "a service did not become healthy; see: $(logs_words)"
  ok "$(project) runs again"
}

backup_dir() { echo "$DIR/backups"; }

# Health shows the last backup. An older database has no such table: nothing is recorded then.
record_backup() { # ok bytes encrypted
  dc exec -T postgres psql -U postgres -d bragnan -q -c \
    "INSERT INTO backup_runs (ok, bytes, encrypted) VALUES ($1, $2, $3)" >/dev/null 2>&1 || true
}

do_backup() { # label
  need_installed
  local label="${1:-}" ts work out recipient keep
  ts="$(date -u +%Y%m%dT%H%M%SZ)"
  recipient="${AGE_RECIPIENT:-$(env_get BACKUP_AGE_RECIPIENT)}"
  step "Backing up${label:+ ($label)}"
  if [ -n "$recipient" ] && ! have age && [ "$DRY" = 0 ]; then
    if may_install "Backups are encrypted with age, which is not installed. Install it now?"; then
      pkg_install age >/dev/null 2>&1 || true
    fi
    have age || die "backups are encrypted for $recipient, but 'age' is not installed (apt install age, or --install-deps)"
  fi
  if [ "$DRY" = 1 ]; then
    info "would dump the database, archive the files${recipient:+ and the vault key, encrypt for $recipient,} and write $(backup_dir)/bragnan-$ts.tar${recipient:+.age}"
    return
  fi
  [ -n "$(dc ps -q postgres 2>/dev/null)" ] || die "the database is not running: start Bragnan first (./install.sh install)"
  BACKING_UP=1
  ensure_db_image
  mkdir -p "$(backup_dir)"
  chmod 700 "$(backup_dir)"
  work="$(mktemp -d "$(backup_dir)/.work-XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$work'; cleanup" EXIT
  # Never the pictures of people's screens: they are of the moment only (ADR-0147).
  dc exec -T postgres pg_dump -U postgres -d bragnan -Fc --exclude-table-data=computer_sights >"$work/database.dump"
  [ -s "$work/database.dump" ] || die "the database dump is empty"
  ok "database dumped ($(du -h "$work/database.dump" | cut -f1))"
  local vol
  vol="$(volume objects)"
  if [ -n "$vol" ]; then
    helper -v "$vol:/data:ro" --entrypoint tar "$PG_IMAGE" -C /data -cf - . >"$work/objects.tar"
    ok "files archived ($(du -h "$work/objects.tar" | cut -f1))"
  fi
  local key=false
  if [ -n "$recipient" ]; then
    helper -v "$DIR/secrets:/s:ro" --entrypoint cat "$PG_IMAGE" /s/master.key >"$work/master.key"
    [ -s "$work/master.key" ] || die "could not read the vault master key"
    key=true
  fi
  cat >"$work/manifest.json" <<EOF
{"format":1,"kind":"compose","created_at":"$ts","bragnan_version":"$(env_get BRAGNAN_VERSION)","includes_master_key":$key}
EOF
  if [ -n "$recipient" ]; then
    out="$(backup_dir)/bragnan-$ts.tar.age"
    local -a to=(-r "$recipient")
    [ -f "$recipient" ] && to=(-R "$recipient")
    tar -C "$work" -cf - . | age "${to[@]}" >"$out"
  else
    out="$(backup_dir)/bragnan-$ts.tar"
    tar -C "$work" -cf "$out" .
  fi
  # An update keeps the plain dump until the new version runs: going back must not need the
  # private key that decrypts the backup, which is not on this machine.
  [ -z "${KEEP_DUMP:-}" ] || mv "$work/database.dump" "$KEEP_DUMP"
  rm -rf "$work"
  chmod 600 "$out"
  (cd "$(backup_dir)" && sha256sum "$(basename "$out")" >"$(basename "$out").sha256")
  BACKING_UP=0
  LAST_BACKUP="$out"
  record_backup true "$(stat -c %s "$out")" "$([ -n "$recipient" ] && echo true || echo false)"
  ok "backup written: $out ($(du -h "$out" | cut -f1))"
  if [ -z "$recipient" ]; then
    warn "this backup is not encrypted and leaves the vault master key out: keep a copy of secrets/master.key, or set --age-recipient"
  fi

  local days gb limits
  keep="${KEEP:-$(env_get BACKUP_KEEP)}"
  days="${KEEP_DAYS:-$(env_get BACKUP_KEEP_DAYS)}"
  gb="${KEEP_GB:-$(env_get BACKUP_KEEP_GB)}"
  keep="${keep:-7}" days="${days:-0}" gb="${gb:-0}"
  if [ "$SAVE_KEEP" = 1 ]; then
    env_put BACKUP_KEEP "$keep"
    env_put BACKUP_KEEP_DAYS "$days"
    env_put BACKUP_KEEP_GB "$gb"
  fi
  limits="the last $keep"
  [ "$days" = 0 ] || limits="$limits, $days days"
  [ "$gb" = 0 ] || limits="$limits, $gb GB"
  local -a old=()
  mapfile -t old < <(find "$(backup_dir)" -maxdepth 1 -type f -name 'bragnan-*.tar*' ! -name '*.sha256' -printf '%T@ %s %p\n' |
    sort -rn | beyond "$keep" "$days" "$gb")
  if [ "${#old[@]}" -gt 0 ]; then
    if [ "$PRUNE" = 1 ]; then
      local f
      for f in "${old[@]}"; do rm -f -- "$f" "$f.sha256"; done
      ok "removed ${#old[@]} backup(s) beyond $limits"
    else
      info "${#old[@]} backup(s) beyond $limits; ./install.sh backup --prune removes them"
    fi
  fi
}

# From "time size path" lines, newest first: the paths beyond a number of backups, an age in days or
# a size in GB (0: no limit). Never the first one.
beyond() { # keep days gb
  awk -v keep="$1" -v days="$2" -v gb="$3" -v now="$(date +%s)" '{
    total += $2
    if (NR > 1 && (NR > keep || (days > 0 && now - $1 > days * 86400) || (gb > 0 && total > gb * 1073741824))) {
      sub(/^[^ ]+ [^ ]+ /, "")
      print
    }
  }'
}

abort_restore() { # new-database reason: undo, restart, stop
  dc exec -T postgres rm -f /tmp/restore.dump /tmp/restore.list >/dev/null 2>&1 || true
  dc exec -T postgres psql -U postgres -d postgres -q -c "DROP DATABASE IF EXISTS $1" >/dev/null 2>&1 || true
  dc up -d >/dev/null 2>&1 || true
  die "$2; the current data was not touched and Bragnan is restarted"
}

# Everything but the database, whatever its state: a service that fails and is started again is "restarting", not
# "running", and it would change the database that was just put back. By container, as a version that adds a service
# leaves one that the files of the version before do not name, and Compose refuses to stop it.
stop_all_but_postgres() {
  if without_containers; then
    dc stop --except postgres >/dev/null
    return
  fi
  local -a ids=()
  mapfile -t ids < <(dc ps -aq | grep -vxF "$(dc ps -aq postgres)" || true)
  [ "${#ids[@]}" -eq 0 ] || docker stop "${ids[@]}" >/dev/null
}

# Puts a dump in place of the database, which is kept under another name. Sets ts and aside.
restore_database() { # dump file
  local dump="$1" dbname
  ts="$(date -u +%Y%m%dT%H%M%SZ)"
  dbname="bragnan_restore_${ts,,}"
  aside="bragnan_before_restore_${ts,,}"

  step "Restoring the database"
  stop_all_but_postgres
  dc up -d postgres >/dev/null
  wait_healthy 300 postgres || die "the database does not start"
  local psql=(dc exec -T postgres psql -v ON_ERROR_STOP=1 -U postgres -d postgres -q)
  "${psql[@]}" -c "CREATE DATABASE $dbname OWNER bragnan_owner"
  # Extensions need a superuser: create the dump's here, then restore everything else as the owner.
  dc exec -T postgres sh -c 'cat > /tmp/restore.dump' <"$dump"
  dc exec -T postgres sh -c "pg_restore -l /tmp/restore.dump | grep -v -E ' EXTENSION | COMMENT - EXTENSION ' > /tmp/restore.list"
  local ext
  for ext in $(dc exec -T postgres sh -c 'pg_restore -l /tmp/restore.dump' | awk '$4 == "EXTENSION" { print $6 }'); do
    [[ "$ext" =~ ^[a-z0-9_]+$ ]] || abort_restore "$dbname" "unexpected extension name in the backup: $ext"
    dc exec -T postgres psql -v ON_ERROR_STOP=1 -U postgres -d "$dbname" -q \
      -c "CREATE EXTENSION IF NOT EXISTS \"$ext\"" || abort_restore "$dbname" "the extension $ext is not available"
  done
  dc exec -T postgres pg_restore -U postgres -d "$dbname" --no-owner --role=bragnan_owner \
    --exit-on-error -L /tmp/restore.list /tmp/restore.dump || abort_restore "$dbname" "the backup could not be restored"
  dc exec -T postgres rm -f /tmp/restore.dump /tmp/restore.list
  "${psql[@]}" <<SQL
SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname IN ('bragnan', '$dbname') AND pid <> pg_backend_pid();
ALTER DATABASE bragnan RENAME TO $aside;
ALTER DATABASE $dbname RENAME TO bragnan;
SQL
  ok "database restored; the previous one is kept as $aside"
}

# Whether a version is another one or newer: a pre-release comes before its release.
version_reached() { version_ge "${1//-/\~}" "${2//-/\~}"; } # version wanted

# The version that made the backup, when it comes back with it (--with-version).
BACK_TO=""

# What was restored does not run here: the database, the files and the key of before come back.
undo_restore() { # files-volume copy-of-it
  local vol="$1" copy="$2" refused="bragnan_refused_${ts,,}"
  step "Going back to the data of before"
  dc logs --no-color --tail 300 >"$DIR/restore-failed-$ts.log" 2>&1 || true
  chmod 600 "$DIR/restore-failed-$ts.log"
  info "what Bragnan said is kept in restore-failed-$ts.log"
  stop_all_but_postgres
  [ -z "$BACK_TO" ] || put_files_back
  dc exec -T postgres psql -v ON_ERROR_STOP=1 -U postgres -d postgres -q <<SQL
SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname IN ('bragnan', '$aside') AND pid <> pg_backend_pid();
ALTER DATABASE bragnan RENAME TO $refused;
ALTER DATABASE $aside RENAME TO bragnan;
DROP DATABASE $refused;
SQL
  if [ -n "$copy" ]; then
    helper -v "$vol:/data" -v "$copy:/before:ro" --entrypoint sh "$PG_IMAGE" -c \
      'find /data -mindepth 1 -delete && cp -a /before/. /data/'
    volume_gone "$copy" || true
  fi
  helper -v "$DIR/secrets:/s" --entrypoint sh "$PG_IMAGE" -c \
    "[ ! -f /s/master.key.before-restore-$ts ] || mv /s/master.key.before-restore-$ts /s/master.key"
  bring_up missing 300 ||
    die "your data is back as it was before, but Bragnan does not start; see: $(logs_words)"
}

do_restore() {
  need_installed
  local file="$RESTORE_FILE" work created made_by running ts aside vol="" copy="" safety="" size
  [ -f "$file" ] || die "no such file: $file"
  file="$(cd "$(dirname "$file")" && pwd)/$(basename "$file")"
  step "Restoring $(basename "$file")"
  if [ -f "$file.sha256" ]; then
    verify "$file" "$(cut -d' ' -f1 <"$file.sha256")"
  else
    warn "no $(basename "$file").sha256 beside it: the file cannot be checked"
    confirm "Restore it anyway?" || die "nothing was changed"
  fi
  ensure_db_image
  work="$(mktemp -d "$(backup_dir)/.restore-XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$work'; cleanup" EXIT
  case "$file" in
    *.age)
      have age || die "'age' is needed to decrypt this backup"
      local id="${IDENTITY:-${BACKUP_AGE_IDENTITY:-}}"
      [ -n "$id" ] || die "give --identity FILE: the age identity that decrypts it"
      age -d -i "$id" "$file" | tar -C "$work" -xf - --no-same-owner
      ;;
    *) tar -C "$work" -xf "$file" --no-same-owner ;;
  esac
  [ -s "$work/database.dump" ] && [ -f "$work/manifest.json" ] || die "this is not a Bragnan backup"
  created="$(grep -o '"created_at":"[^"]*"' "$work/manifest.json" | cut -d'"' -f4)"
  made_by="$(grep -o '"bragnan_version":"[^"]*"' "$work/manifest.json" | cut -d'"' -f4)"
  running="$(env_get BRAGNAN_VERSION)"
  info "backup made $created, of version $made_by"
  # A version cannot read the database of a newer one. Names such as latest say nothing of it.
  if [[ "$made_by" =~ ^[0-9]+\. && "$running" =~ ^[0-9]+\. ]] && ! version_reached "$running" "$made_by"; then
    die "this backup was made by Bragnan $made_by, newer than the $running that runs here: update Bragnan first"
  fi
  if [ "$WITH_VERSION" = 1 ] && [ "$made_by" != "$running" ]; then
    # It becomes part of an address: nothing but a version.
    [[ "$made_by" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] ||
      die "this backup does not say which published version made it: restore it without --with-version"
    BACK_TO="$made_by"
    STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
    VERSION="$made_by"
    choose_version
    preflight
    preflight_result
    choose_images
    choose_url
    resolve_source update
  fi
  say ""
  say "  This replaces the database and the files of $(project) with the backup's."
  [ -z "$BACK_TO" ] || say "  Bragnan $BACK_TO, which made it, takes the place of $running."
  say "  Nothing is deleted: the current database is renamed, the current files are copied to"
  say "  their own volume, and a backup is taken first."
  if [ "$YES" = 0 ]; then
    can_ask || die "no terminal to confirm: run with --yes to restore without asking"
    ask "Type restore to continue" ""
    [ "$REPLY" = restore ] || die "nothing was changed"
  fi
  if [ "$DRY" = 1 ]; then
    [ -z "$BACK_TO" ] || info "would download Bragnan $BACK_TO first, and start it instead of $running"
    info "would back up, stop the services, restore into a new database and swap it in, copy the current files aside and unpack the backup's"
    return
  fi

  # On its own line: a command that fails inside a condition would be passed over.
  if [ -n "$BACK_TO" ] && without_containers; then get_folder "$BACK_TO"; fi
  if [ -n "$BACK_TO" ] && [ "$(pull_policy always)" = always ]; then
    fetch_version "$BACK_TO" || die "could not download $BACK_TO; nothing was changed and $running still runs"
  fi
  quiet_down restart
  if [ "$NO_BACKUP" = 0 ]; then
    do_backup "before the restore"
    safety="$LAST_BACKUP"
  fi
  # do_backup replaced the trap; keep the unpacked backup until the end.
  # shellcheck disable=SC2064
  trap "rm -rf '$work'; cleanup" EXIT

  restore_database "$work/database.dump"

  if [ -f "$work/objects.tar" ]; then
    step "Restoring the files"
    vol="$(volume objects)"
    [ -n "$vol" ] || die "the files volume of $(project) is missing"
    copy="${vol}-before-restore-${ts,,}"
    volume_beside "$vol" "$copy"
    helper -v "$vol:/from:ro" -v "$copy:/to" --entrypoint sh "$PG_IMAGE" -c 'cp -a /from/. /to/'
    helper -v "$vol:/data" -v "$work:/backup:ro" --entrypoint sh "$PG_IMAGE" -c \
      'find /data -mindepth 1 -delete && tar -C /data -xf /backup/objects.tar && chown -R '"$MASTER_KEY_UID:$MASTER_KEY_UID"' /data'
    ok "files restored; the previous ones are kept in $copy"
  fi

  if [ -f "$work/master.key" ]; then
    step "Restoring the vault master key"
    local said
    said="$(helper -v "$DIR/secrets:/s" -v "$work:/backup:ro" --entrypoint sh "$PG_IMAGE" -c "
      set -e
      if [ -f /s/master.key ] && ! cmp -s /s/master.key /backup/master.key; then
        cp -p /s/master.key /s/master.key.before-restore-$ts
        echo kept
      fi
      cp /backup/master.key /s/master.key
      chown $MASTER_KEY_UID:$MASTER_KEY_UID /s/master.key
      chmod 600 /s/master.key")"
    [ "$said" != kept ] || info "the previous key is kept as secrets/master.key.before-restore-$ts"
    ok "vault master key restored"
  elif [ -f "$DIR/secrets/master.key" ]; then
    info "this backup has no vault key: the current secrets/master.key stays; it must be the one the backup was made with"
  fi

  # The pause was written in the database that was replaced; the worker ends the backup's own.
  QUIET=0
  # Only now: the version that ran must not find the database of the other one, nor the other way round. Apart, and not
  # in the condition below, where a command that fails would be passed over: whatever stops there brings back what was there.
  local placed=0
  if [ -n "$BACK_TO" ]; then
    set +e
    (
      set -e
      put_in_place
    )
    placed=$?
    set -e
  fi
  if [ "$placed" != 0 ] || ! bring_up missing 300; then
    undo_restore "$vol" "$copy"
    die "Bragnan${BACK_TO:+ $BACK_TO} did not start with this backup, so your data is back as it was before${BACK_TO:+, with $running}"
  fi
  if [ -n "$BACK_TO" ]; then
    rm -f "$ENV_FILE.before-$STAMP"
    # Its own installer comes back with it, as with an update.
    [ ! -f "$SRC/install.sh" ] || place "$SRC/install.sh" "$DIR/install.sh" 700
    if without_containers; then tidy_folders; fi
    ok "$(project) runs $BACK_TO again"
  fi
  # The restored database knows nothing of the backup made just now, which Health shows.
  if [ -n "$safety" ]; then
    size="$(stat -c %s "$safety")"
    case "$safety" in *.age) record_backup true "$size" true ;; *) record_backup true "$size" false ;; esac
  fi
  say ""
  say "  Restored from the backup of $created."
  # An encrypted one cannot be read on this machine: the copies are then the quick way back.
  if [ "$TIDY" = 1 ] && [ -n "$safety" ] && [ "${safety%.age}" = "$safety" ]; then
    if dc exec -T postgres dropdb -U postgres "$aside"; then aside=""; fi
    if [ -n "$copy" ] && volume_gone "$copy"; then copy=""; fi
    say "  What was there before is in $(basename "$safety")."
  fi
  [ -n "$aside$copy" ] || return 0
  say "  Kept aside, to remove once you are satisfied:"
  [ -z "$aside" ] || say "    database: $(compose_words) exec postgres dropdb -U postgres $aside"
  [ -z "$copy" ] || say "    files:    $(volume_rm_words) $copy"
}

# ---------------------------------------------------------------------------------------------
# Questions on the terminal, the first administrator, the summary

# Asked on a first interactive install when no address option was given.
wizard() {
  can_ask || return 0
  installed && return 0
  # Its own questions come later; it needs no address of this machine.
  if [ -n "$WAY_IN" ]; then
    LOCAL_ONLY=1
    return 0
  fi
  [ -z "$DOMAIN$URL$TLS" ] || return 0
  step "How people will reach Bragnan"
  say "  With a domain name that points at this server, Bragnan gets an https address and its"
  say "  certificate (Let's Encrypt). Without one, it answers on this machine only: fine to try it."
  say "  A server at home, behind a router? Type tailscale (your own devices reach it) or cloudflare"
  say "  (anyone with its address, on a domain you have there): no port to open."
  ask "  Domain name (e.g. bragnan.example.org), tailscale, cloudflare, or Enter for this machine only" ""
  local d="${REPLY,,}"
  case "$d" in
    tailscale | cloudflare)
      WAY_IN="$d"
      LOCAL_ONLY=1
      return 0
      ;;
  esac
  d="${d#https://}"
  d="${d#http://}"
  d="${d%%/*}"
  if [ -z "$d" ]; then
    LOCAL_ONLY=1
    return 0
  fi
  [[ "$d" =~ ^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$ ]] ||
    die "that does not look like a domain name: $d"
  if port_busy 80 || port_busy 443; then
    say "  Ports 80 and 443 are taken by another web server on this machine."
    if confirm_yes "  Is it your reverse proxy? Bragnan then answers on 127.0.0.1 and you point $d at it"; then
      TLS=none
      URL="https://$d"
      return 0
    fi
    die "free ports 80 and 443 for Bragnan's certificate, or run this again and choose your reverse proxy"
  fi
  DOMAIN="$d"
  TLS=caddy
}

# How much the assistant does without asking (docs/guide/autonomy.md, ADR-0097). Only the first visit
# reads it, where it can still be changed; afterwards it is in Administration, Autonomy.
autonomy() { # fresh: 1 on a first install, which may ask
  if [ -z "$INSTALL_MODE" ]; then
    [ "$1" = 1 ] && can_ask || return 0
    step "How much the assistant does without asking"
    say "  1. Careful: it asks before every sensitive action, such as sending an email."
    say "  2. Free for administrators: it acts without asking for the people who run Bragnan, and"
    say "     stays careful for everyone else."
    say "  3. Free: it acts without asking, for everyone. An assistant can be wrong, or be misled by"
    say "     what it reads."
    say "  Where it is free, it still asks before paying, using a secret of the vault, deleting for"
    say "  good, and sending something out after reading a web page or an email. All of it can be"
    say "  changed later in Administration, Autonomy."
    while :; do
      ask "  Your choice (1, 2 or 3)" 1
      case "$REPLY" in
        1) INSTALL_MODE=careful ;;
        2) INSTALL_MODE=free_for_admins ;;
        3) INSTALL_MODE=free ;;
        *) continue ;;
      esac
      break
    done
  elif [ "$1" = 0 ]; then
    warn "--mode is for a first install: change it in Administration, Autonomy"
    return 0
  fi
  env_put BRAGNAN_INSTALL_MODE "$INSTALL_MODE"
}

# Science kits (docs/operations/kits.md, ADR-0100): only the first account reads the list, and the
# worker installs them in the background; afterwards they are in Administration, Kits.
kits() { # fresh: 1 on a first install, which may ask
  local n kit chosen=""
  if [ "$INSTALL_KITS" = - ]; then
    [ "$1" = 1 ] && [ "$SANDBOX_ON" = 1 ] && can_ask || return 0
    step "Science kits"
    say "  Ready-made software for the workshop, installed once for everyone (each 0.4 to 3.5 GB of disk):"
    n=1
    for kit in $KITS; do
      say "  $n. $kit"
      n=$((n + 1))
    done
    say "  They can be added or removed at any time in Administration, Kits."
    while :; do
      ask "  Numbers separated by spaces, or Enter for none" ""
      chosen=""
      for n in $REPLY; do
        [[ "$n" =~ ^[0-9]+$ ]] && [ "$n" -ge 1 ] && [ "$n" -le 16 ] || { chosen=bad; break; }
        chosen="$chosen $(echo "$KITS" | cut -d' ' -f"$n")"
      done
      [ "$chosen" = bad ] || break
    done
    INSTALL_KITS="${chosen# }"
  elif [ "$1" = 0 ] && [ -n "$INSTALL_KITS" ]; then
    warn "--kits is for a first install: add kits in Administration, Kits"
    return 0
  fi
  [ -n "$INSTALL_KITS" ] || return 0
  if [ "$SANDBOX_ON" = 0 ]; then
    warn "science kits run in the code sandbox, which is off: none is installed"
    return 0
  fi
  env_put BRAGNAN_INSTALL_KITS "${INSTALL_KITS// /,}"
  info "kits installed in the background after the first account: ${INSTALL_KITS// /, }"
}

# What this Bragnan can do for everyone (ADR-0157): what is on from the start, or a list to tick. Only the first
# account reads the answer; afterwards it is in Administration, Features.
F_ID=() F_ON=() F_FIRST=() F_NAME=() F_ABOUT=()
features() { # fresh: 1 on a first install, which may ask
  local id on needs marks name about i out=""
  if [ "$1" = 0 ]; then
    [ -z "$INSTALL_FEATURES$INSTALL_NO_FEATURES" ] ||
      warn "--features and --no-features are for a first install: change them in Administration, Features"
    return 0
  fi
  while IFS='|' read -r id on needs marks name about; do
    if [ "$needs" = sandbox ] && [ "$SANDBOX_ON" = 0 ]; then
      [[ " $INSTALL_FEATURES " != *" $id "* ]] || warn "$id runs in the code sandbox, which is off: it is left out"
      continue
    fi
    F_ID+=("$id") F_FIRST+=("$on") F_ABOUT+=("$about") F_NAME+=("$name${marks:+ ($marks)}")
    if [[ " $INSTALL_FEATURES " == *" $id "* ]]; then
      on=on
    elif [[ " $INSTALL_NO_FEATURES " == *" $id "* ]]; then
      on=off
    fi
    F_ON+=("$on")
  done <<<"$FEATURES"
  if [ -z "$INSTALL_FEATURES$INSTALL_NO_FEATURES" ] && can_ask; then
    step "What Bragnan can do"
    say "  What is safe and needs nothing is on from the start. What opens a way in, or takes room on this"
    say "  server, waits for you. Everything can be changed later in Administration, Features."
    say "  1. Keep the choices of Bragnan"
    say "  2. Choose from the list"
    while :; do
      ask "  Your choice (1 or 2)" 1
      case "$REPLY" in 1 | 2) break ;; esac
    done
    if [ "$REPLY" = 2 ]; then tick_features || number_features; fi
  fi
  for i in "${!F_ID[@]}"; do
    [ "${F_ON[i]}" != "${F_FIRST[i]}" ] || continue
    if [ "${F_ON[i]}" = on ]; then out="$out,${F_ID[i]}"; else out="$out,-${F_ID[i]}"; fi
  done
  [ -n "$out" ] || return 0
  env_put BRAGNAN_INSTALL_FEATURES "${out#,}"
}

toggle_feature() { # index
  if [ "${F_ON[$1]}" = on ]; then F_ON[$1]=off; else F_ON[$1]=on; fi
}

draw_features() { # first shown, how many, the one under the cursor, columns
  local i mark here
  for ((i = $1; i < $1 + $2; i++)); do
    mark=" " here=" "
    [ "${F_ON[i]}" = off ] || mark="x"
    [ "$i" != "$3" ] || here=">"
    # shellcheck disable=SC2059 # the colours are in the format
    printf "\r  $([ "$here" = " " ] || printf '%s' "$B")%s\033[K$N\n" "$(cut -c "1-$(($4 - 4))" <<<"$here [$mark] ${F_NAME[i]}")"
    printf '\r  %s%s%s\033[K\n' "$D" "$(cut -c "1-$(($4 - 4))" <<<"      ${F_ABOUT[i]}")" "$N"
  done
  printf '\r  %s\033[K\n' "$(cut -c "1-$(($4 - 4))" <<<"$((${3} + 1)) of ${#F_ID[@]}. Up and down to move, Space to tick, Enter to go on")"
}

tick_features() { # no when this terminal cannot draw it
  local size rows cols shown first=0 at=0 k more
  case "${TERM:-dumb}" in dumb | unknown) return 1 ;; esac
  size="$(stty size </dev/tty 2>/dev/null)" || return 1
  read -r rows cols <<<"$size"
  [ "${rows:-0}" -ge 10 ] && [ "${cols:-0}" -ge 40 ] || return 1
  shown=$(((rows - 3) / 2))
  [ "$shown" -le "${#F_ID[@]}" ] || shown="${#F_ID[@]}"
  TTY_WAS="$(stty -g </dev/tty)"
  stty -echo -icanon min 1 time 0 </dev/tty
  printf '\n\033[?25l' >/dev/tty
  while :; do
    [ "$at" -ge "$first" ] || first="$at"
    [ "$at" -lt $((first + shown)) ] || first=$((at - shown + 1))
    draw_features "$first" "$shown" "$at" "$cols" >/dev/tty
    IFS= read -r -s -n 1 -d '' k </dev/tty || k=$'\n'
    if [ "$k" = $'\033' ]; then
      IFS= read -r -s -n 2 -t 1 -d '' more </dev/tty || more=""
      k="$k$more"
    fi
    case "$k" in
      $'\n' | $'\r') break ;;
      ' ') toggle_feature "$at" ;;
      $'\033[A' | $'\033OA' | k) at=$(((at - 1 + ${#F_ID[@]}) % ${#F_ID[@]})) ;;
      $'\033[B' | $'\033OB' | j) at=$(((at + 1) % ${#F_ID[@]})) ;;
    esac
    printf '\033[%dA' $((shown * 2 + 1)) >/dev/tty
  done
  tty_back
}

TTY_WAS=""
tty_back() { # the terminal as it was before the list
  [ -n "$TTY_WAS" ] || return 0
  stty "$TTY_WAS" </dev/tty 2>/dev/null || true
  printf '\033[?25h' >/dev/tty 2>/dev/null || true
  TTY_WAS=""
}

number_features() { # the same without drawing: numbers change what they name
  local i n
  while :; do
    for i in "${!F_ID[@]}"; do
      say "  $((i + 1)). [$([ "${F_ON[i]}" = on ] && printf x || printf ' ')] ${F_NAME[i]}"
      say "         ${F_ABOUT[i]}"
    done
    ask "  Numbers to change, separated by spaces, or Enter to go on" ""
    [ -n "$REPLY" ] || return 0
    for n in $REPLY; do
      if [[ "$n" =~ ^[0-9]{1,3}$ ]] && [ "$n" -ge 1 ] && [ "$n" -le "${#F_ID[@]}" ]; then toggle_feature "$((n - 1))"; fi
    done
  done
}

about_browser() { # what the question says of each
  case "$1" in
    auto) printf 'Automatic, recommended: the %s suits this server' "$2" ;;
    full) printf 'Complete browser (Chromium): the most accepted by sites. You can watch it and take over' ;;
    light) printf 'Light browser (Chromium without a window): takes less memory, more sites refuse it' ;;
    chrome) printf 'Google Chrome: a few difficult sites accept it. Downloaded from Google, under its terms' ;;
    text) printf 'Text only (Lightpanda): the fastest and smallest. Nobody can watch it or take over' ;;
  esac
}

# Which browser the assistant opens pages with (ADR-0153): only the first account reads the answer, and nothing is
# downloaded before an administrator turns the browser on. Afterwards it is in Administration, Instance.
browser() { # fresh: 1 on a first install, which may ask
  local n engine mem_kb suits="light browser"
  if [ -z "$INSTALL_BROWSER" ]; then
    [ "$1" = 1 ] && [ "$SANDBOX_ON" = 1 ] && can_ask || return 0
    mem_kb="$(awk '/^MemTotal:/ { print $2 }' /proc/meminfo 2>/dev/null || echo 0)"
    [ "$((${mem_kb:-0} / 1024))" -lt "$BROWSER_FULL_FROM_MB" ] || suits="complete browser"
    step "The assistant's browser"
    say "  To open web pages. It is downloaded once you turn the browser on in Administration, Instance,"
    say "  where you can also choose another one."
    n=1
    for engine in $BROWSERS; do
      say "  $n. $(about_browser "$engine" "$suits")"
      n=$((n + 1))
    done
    while :; do
      ask "  Your choice (1 to $((n - 1)))" 1
      [[ "$REPLY" =~ ^[0-9]$ ]] && [ "$REPLY" -ge 1 ] && [ "$REPLY" -lt "$n" ] && break
    done
    INSTALL_BROWSER="$(echo "$BROWSERS" | cut -d' ' -f"$REPLY")"
  elif [ "$1" = 0 ]; then
    warn "--browser is for a first install: choose it in Administration, Instance"
    return 0
  elif [ "$SANDBOX_ON" = 0 ]; then
    warn "the browser runs in the code sandbox, which is off: --browser is left out"
    return 0
  fi
  env_put BRAGNAN_INSTALL_BROWSER "$INSTALL_BROWSER"
}

# The browser of the helpers of a big request (ADR-0161), asked and read the same way.
helpers_browser() { # fresh: 1 on a first install, which may ask
  if [ -z "$INSTALL_HELPERS" ]; then
    [ "$1" = 1 ] && [ "$SANDBOX_ON" = 1 ] && can_ask || return 0
    step "The browser of its helpers"
    say "  For a big request, the assistant hands parts of the work to helpers that read side by side."
    say "  1. Text only (Lightpanda), recommended: about 300 MB of memory each, against 1 GB"
    say "  2. Light browser (Chromium without a window): about 800 MB each"
    say "  3. The same as the assistant: nothing more to download, the most memory"
    while :; do
      ask "  Your choice (1 to 3)" 1
      [[ "$REPLY" =~ ^[1-3]$ ]] && break
    done
    INSTALL_HELPERS="$(echo "$HELPERS_BROWSERS" | cut -d' ' -f"$REPLY")"
  elif [ "$1" = 0 ]; then
    warn "--helpers-browser is for a first install: choose it in Administration, Instance"
    return 0
  elif [ "$SANDBOX_ON" = 0 ]; then
    warn "browsers run in the code sandbox, which is off: --helpers-browser is left out"
    return 0
  fi
  env_put BRAGNAN_INSTALL_HELPERS_BROWSER "$INSTALL_HELPERS"
}

# How the home screen is arranged (ADR-0156). Only the first account reads the answer; afterwards it is in
# Administration, Instance, and everyone chooses their own in My Bragnan.
layout() { # fresh: 1 on a first install, which may ask
  local n id chosen
  if [ -z "$INSTALL_LAYOUT" ]; then
    [ "$1" = 1 ] && can_ask || return 0
    step "The home screen"
    say "  How it is arranged for who has not chosen: everyone can choose another in My Bragnan, with"
    say "  or without the sphere."
    n=1
    for id in $LAYOUTS; do
      say "  $n. $(about_layout "$id" | fold -s -w 88 | sed '2,$s/^/     /')"
      n=$((n + 1))
    done
    while :; do
      ask "  Your choice (1 to $((n - 1))), to see it" 1
      [[ "$REPLY" =~ ^[0-9]$ ]] && [ "$REPLY" -ge 1 ] && [ "$REPLY" -lt "$n" ] || continue
      chosen="$(echo "$LAYOUTS" | cut -d' ' -f"$REPLY")"
      draw_layout "$chosen" | sed 's/^/  /'
      confirm_yes "  This one?" && break
    done
    INSTALL_LAYOUT="$chosen"
  elif [ "$1" = 0 ]; then
    warn "--layout is for a first install: choose it in Administration, Instance"
    return 0
  fi
  env_put BRAGNAN_INSTALL_LAYOUT "$INSTALL_LAYOUT"
}

# A clickable link where the terminal shows them (OSC 8), the plain address everywhere else.
link() {
  if [ "$OUT_TTY" = 1 ] && [ "${TERM:-dumb}" != dumb ]; then
    local st=$'\033\\'
    printf '\033]8;;%s%s%s\033]8;;%s' "$1" "$st" "$1" "$st"
  else
    printf '%s' "$1"
  fi
}

instance_set_up() { # yes when an account exists
  [ "$(dc exec -T postgres psql -U postgres -d bragnan -Atc 'SELECT EXISTS (SELECT 1 FROM users)' 2>/dev/null | tr -d '[:space:]')" = t ]
}

# A guess for the first account: the first device that opens the app gives the right one (ADR-0227).
host_timezone() {
  local tz=""
  have timedatectl && tz="$(timedatectl show -p Timezone --value 2>/dev/null || true)"
  [ -n "$tz" ] || tz="$(readlink /etc/localtime 2>/dev/null | sed 's#.*/zoneinfo/##' || true)"
  [[ "$tz" =~ ^[A-Za-z_]+(/[A-Za-z0-9_+-]+)*$ ]] || tz=UTC
  printf '%s' "$tz"
}

host_locale() {
  local code="${LC_ALL:-${LANG:-}}"
  code="${code%%[_.@]*}"
  case "$code" in
    fr|es|it|de|nl|pt|sv|da|nb|fi|zh|ja|ko|ar|hi|az|hy|ka|tr|ru|uk) printf '%s' "$code" ;;
    no|nn) printf 'nb' ;;
    *) printf 'en' ;;
  esac
}

create_admin() { # email, password, then --name N or --first-name F --last-name L -> 0, or the reason on stdout
  local out email="$1" password="$2"
  shift 2
  if out="$(printf '%s\n' "$password" | dc exec -T api bragnan admin create --email "$email" "$@" \
    --locale "$(host_locale)" --timezone "$(host_timezone)" --password-stdin 2>&1)"; then
    return 0
  fi
  sed -n 's/^Error: //p' <<<"$out" | head -n 1
  return 1
}

# Sets ADMIN_DONE to the administrator's email, or prints the setup link.
first_admin() {
  ADMIN_DONE=""
  if instance_set_up; then
    ok "an administrator account exists already"
    ADMIN_DONE=existing
    return 0
  fi
  if [ -n "$ADMIN_EMAIL$ADMIN_PASSWORD_FILE" ]; then
    [ -n "$ADMIN_EMAIL" ] && [ -n "$ADMIN_PASSWORD_FILE" ] || die "--admin-email and --admin-password-file go together"
    [ -r "$ADMIN_PASSWORD_FILE" ] || die "cannot read $ADMIN_PASSWORD_FILE"
    local why
    if why="$(create_admin "$ADMIN_EMAIL" "$(head -n 1 "$ADMIN_PASSWORD_FILE")" --name "${ADMIN_NAME:-Administrator}")"; then
      ok "administrator $ADMIN_EMAIL created"
      ADMIN_DONE="$ADMIN_EMAIL"
    else
      warn "the administrator was not created: $why"
      setup_link
    fi
    return 0
  fi
  if ! can_ask; then
    setup_link
    return 0
  fi
  step "The first administrator"
  if ! confirm_yes "  Create the administrator account now?"; then
    setup_link
    return 0
  fi
  local email="" name="" last="" pw pw2 why tries=0
  while [ "$tries" -lt 5 ]; do
    tries=$((tries + 1))
    if [ -z "$name" ]; then # asked again only when the email or the name was refused
      ask "  Email (they sign in with it)" "$email"
      email="$REPLY"
      [[ "$email" == ?*@?*.?* ]] || { warn "that is not an email address"; continue; }
      ask "  First name" "${email%%@*}"
      name="$REPLY"
      ask "  Last name (optional)" "$last"
      last="$REPLY"
    fi
    printf '  Password (12 characters or more, not shown): ' >/dev/tty
    IFS= read -r -s pw </dev/tty || pw=""
    printf '\n  Same password again: ' >/dev/tty
    IFS= read -r -s pw2 </dev/tty || pw2=""
    printf '\n' >/dev/tty
    [ "$pw" = "$pw2" ] || { warn "the two passwords differ"; continue; }
    if why="$(create_admin "$email" "$pw" --first-name "$name" --last-name "$last")"; then
      ok "administrator $email created"
      ADMIN_DONE="$email"
      return 0
    fi
    warn "${why:-the account could not be created}"
    case "$why" in *password*) ;; *) name="" ;; esac
  done
  warn "no administrator was created; use the link below instead"
  setup_link
}

summary() {
  local url bar w
  url="$(env_get BRAGNAN_PUBLIC_URL)"
  bar="$(printf '─%.0s' $(seq 1 60))"
  say ""
  say "  ${G}╭${bar}╮${N}"
  printf '  %s│%s %s✓ Bragnan is ready%s%*s%s│%s\n' "$G" "$N" "$B" "$N" 41 "" "$G" "$N"
  say "  ${G}╰${bar}╯${N}"
  printf '    %-10s %s\n' "Open" "$(link "$url")"
  case "$ADMIN_DONE" in
    "") printf '    %-10s %s\n' "Account" "create it with the one-time link above" ;;
    existing) ;;
    *) printf '    %-10s %s\n' "Sign in" "$ADMIN_DONE" ;;
  esac
  printf '    %-10s %s\n' "Folder" "$DIR (settings in .env)"
  printf '    %-10s %s\n' "Commands" "$DIR/install.sh status | backup | update | help"
  case "$DOCS_URL" in *@*) ;; *) printf '    %-10s %s\n' "Docs" "$(link "$DOCS_URL")" ;; esac
  case "$url" in
    "http://127.0.0.1:$(env_get BRAGNAN_HTTP_PORT)" | "http://localhost:$(env_get BRAGNAN_HTTP_PORT)")
      say ""
      if in_wsl; then
        say "  Open this address in your browser, on Windows."
        say "  ${Y}!${N} Windows stops this Linux, and Bragnan with it, when no window uses it. To keep it running:"
        case "$DOCS_URL" in *@*) ;; *) say "    $(link "$DOCS_URL/operations/install-windows")" ;; esac
      else
        say "  ${D}From another computer: ssh -L $(env_get BRAGNAN_HTTP_PORT):127.0.0.1:$(env_get BRAGNAN_HTTP_PORT) <you>@<this server>, then open $url${N}"
      fi
      ;;
  esac
  if [ "${#WARNINGS[@]}" -gt 0 ]; then
    say ""
    say "  ${Y}To look at (${#WARNINGS[@]}):${N}"
    for w in "${WARNINGS[@]}"; do printf '    %s!%s %s\n' "$Y" "$N" "$w"; done
  fi
  dns_reminder
}

# ---------------------------------------------------------------------------------------------
# Commands

cmd_check() {
  choose_version
  preflight
  say ""
  if [ "$PROBLEMS" -gt 0 ]; then
    die "to fix before installing: $WRONG"
  fi
  ok "ready to install in $DIR (project $PROJECT_NAME, web app on ${BIND:-127.0.0.1}:$PORT_CHOSEN${DOMAIN_CHOSEN:+, https://$DOMAIN_CHOSEN with Caddy})"
}

cmd_install() {
  STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
  local fresh=1
  installed && fresh=0
  choose_version
  tell part docker
  ensure_docker
  if [ "$PROBLEMS" -gt 0 ]; then die "nothing was changed: $WRONG"; fi
  tell part settings
  if [ "$fresh" = 0 ] && [ -n "$DOMAIN$URL$TLS" ] && [ -n "$(env_get BRAGNAN_WAY_IN)" ]; then
    die "people reach this Bragnan through $(env_get BRAGNAN_WAY_IN): $DIR/install.sh way-in off first"
  fi
  way_in_ready
  wizard
  preflight
  preflight_result
  if [ "$fresh" = 1 ] && [ "$TLS_CHOSEN" = caddy ]; then wait_for_dns "$DOMAIN_CHOSEN"; fi
  if [ "${COEXIST:-0}" = 1 ] && ! installed && [ "$DRY" = 0 ]; then
    confirm "Install Bragnan beside what already runs here?" || die "nothing was changed"
  fi
  choose_images
  choose_url
  resolve_source install
  place_files
  if without_containers; then get_folder "$VERSION_CHOSEN"; fi
  write_env
  native_accounts
  master_key
  if [ "$fresh" = 1 ]; then
    way_in
  elif [ -n "$WAY_IN" ]; then
    warn "--way-in is for a first install; now: $DIR/install.sh way-in $WAY_IN"
    WAY_IN=""
  fi
  tell part options
  manager
  sandbox "$fresh"
  search "$fresh"
  memory_search "$fresh"
  count_installs "$fresh"
  models "$fresh"
  autonomy "$fresh"
  features "$fresh"
  browser "$fresh"
  helpers_browser "$fresh"
  layout "$fresh"
  kits "$fresh"
  if [ "$DRY" = 1 ]; then
    start "$(pull_policy missing)"
    say ""
    ok "dry run: nothing was changed"
    return
  fi
  if [ "$PROGRESS" = 1 ]; then
    # The longest part, said apart from the start. What could not come is said by the start.
    tell part download
    dc pull --quiet --policy "$(pull_policy missing)" || true
  fi
  tell part start
  start "$(pull_policy missing)"
  [ -z "$WAY_IN" ] || way_in_done
  first_admin
  summary
  tell address "$(env_get BRAGNAN_PUBLIC_URL)"
  tell ready
}

schema_version() {
  dc exec -T postgres psql -U postgres -d bragnan -tAqc "SELECT count(*) FROM _sqlx_migrations" 2>/dev/null || echo "?"
}

KEPT_FILES=(compose.yml Caddyfile initdb/01-roles.sh install.sh .env)
put_files_back() {
  local f
  for f in "${KEPT_FILES[@]}"; do
    [ ! -f "$DIR/$f.before-$STAMP" ] || cp -p "$DIR/$f.before-$STAMP" "$DIR/$f"
  done
}

# The new version does not run: the previous files, settings and (when the new version changed it)
# database come back, then the previous version starts.
go_back() { # from-version schema-before
  local from="$1" before="$2" after ts aside=""
  step "Going back to $from"
  dc logs --no-color --tail 300 >"$DIR/update-failed-$STAMP.log" 2>&1 || true
  chmod 600 "$DIR/update-failed-$STAMP.log"
  info "what the new version said is kept in update-failed-$STAMP.log"
  # Before the database is looked at: the new version may still be changing it.
  stop_all_but_postgres
  after="$(schema_version)"
  put_files_back
  if [ "$before" != "$after" ]; then
    [ -s "$KEEP_DUMP" ] ||
      die "the database was changed by the new version and there is no backup to go back with; see $DIR/update-failed-$STAMP.log"
    restore_database "$KEEP_DUMP"
  fi
  bring_up missing 300 || die "$from does not start either; see: $(logs_words)"
  if without_containers; then tidy_folders; fi
  [ -z "$aside" ] || info "the database as the new version left it is kept as $aside"
}

# The images of earlier versions, which nothing starts any more: several GB for each update, with those the sandbox
# downloaded. Only published ones, which come back if somebody ever asks for that version again; never one a
# container uses, nor a version another Bragnan of this server runs.
old_images() { # says each one that can go
  local prefix="${SERVER_CHOSEN%bragnan-server}" used others ref tag
  # Built here: nothing could download them again.
  case "$prefix" in "$SERVER_CHOSEN" | "") return 0 ;; esac
  used="$(docker ps -a --format '{{.Image}}' 2>/dev/null || true)"
  others="$(docker ps -a --format '{{.Label "com.docker.compose.project"}} {{.Image}}' 2>/dev/null |
    awk -v mine="$(project)" 'NF == 2 && $1 != mine { print $2 }' || true)"
  while IFS= read -r ref; do
    tag="${ref##*:}"
    case "$ref" in "$prefix"bragnan-*) ;; *) continue ;; esac
    grep -qE '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$' <<<"$tag" || continue
    [ "$tag" != "$VERSION_CHOSEN" ] || continue
    [ "$(printf '%s\n' "$tag" "$VERSION_CHOSEN" | sort -V | head -n 1)" = "$tag" ] || continue
    ! grep -qxF "$ref" <<<"$used" || continue
    ! grep -qE "bragnan-[a-z-]+:${tag//./\\.}\$" <<<"$others" || continue
    printf '%s\n' "$ref"
  done < <(docker image ls --format '{{.Repository}}:{{.Tag}}' 2>/dev/null)
}
tidy_images() {
  local ref gone=0
  while IFS= read -r ref; do
    if docker image rm "$ref" >/dev/null 2>&1; then gone=$((gone + 1)); fi
  done < <(old_images)
  [ "$gone" = 0 ] || info "$gone image(s) of earlier versions removed from the disk"
}

# The files and the settings of the version chosen; put_files_back undoes it.
put_in_place() {
  [ "$DRY" = 1 ] || cp -p "$ENV_FILE" "$ENV_FILE.before-$STAMP"
  place_files
  write_env
  master_key
  manager
  sandbox 0
  search 0
  count_installs 0
}

# Everything another version needs, while the one that is there still runs: nothing changes without it. Its services
# are read from its own files, with the settings as they will be.
fetch_version() { # version
  step "Downloading $1"
  tmpdir
  grep -vE '^BRAGNAN_(VERSION|SERVER_IMAGE|WEB_IMAGE)=' "$ENV_FILE" >"$TMP/version.env" || true
  printf 'BRAGNAN_VERSION=%s\nBRAGNAN_SERVER_IMAGE=%s\nBRAGNAN_WEB_IMAGE=%s\n' "$1" "$SERVER_CHOSEN" "$WEB_CHOSEN" >>"$TMP/version.env"
  chmod 600 "$TMP/version.env"
  dc --project-directory "$DIR" -f "$SRC/compose.yml" --env-file "$TMP/version.env" pull --quiet
}

cmd_update() {
  need_installed
  STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
  choose_version
  local from before
  from="$(env_get BRAGNAN_VERSION)"
  step "Updating $(project) from $from to $VERSION_CHOSEN"
  preflight
  preflight_result
  choose_images
  choose_url
  resolve_source update
  # The release brings its own installer, which knows what the new version needs: it takes over.
  if [ -f "$SRC/install.sh" ] && [ "$SCRIPT_PATH" = "$DIR/install.sh" ] && ! cmp -s "$SRC/install.sh" "$SCRIPT_PATH"; then
    info "continuing with the installer of $VERSION_CHOSEN"
    cp "$SRC/install.sh" "$TMP/install.sh"
    tar -C "$(dirname "$SRC")" -czf "$TMP/handover.tar.gz" "$(basename "$SRC")"
    bash "$TMP/install.sh" "${ORIG_ARGS[@]}" --dir "$DIR" --version "$VERSION_CHOSEN" \
      --bundle "$TMP/handover.tar.gz" --sha256 "$(sha_of "$TMP/handover.tar.gz")"
    return
  fi
  confirm "Update now? A backup is taken first." || [ "$DRY" = 1 ] || die "nothing was changed"
  # Beside the version that runs: when it cannot be had, nothing was changed.
  if without_containers; then get_folder "$VERSION_CHOSEN"; fi
  before="$(schema_version)"
  KEEP_DUMP="$(backup_dir)/.before-update-$STAMP.dump"
  # With the images already here (the manager fetches them first), nothing changes after the backup.
  [ "$(pull_policy always)" = always ] || quiet_down update "$VERSION_CHOSEN"
  if [ "$NO_BACKUP" = 0 ]; then
    if [ -n "$(dc ps -q postgres 2>/dev/null)" ]; then
      do_backup "before the update"
    else
      warn "the database is not running, so no backup was taken"
    fi
  fi
  put_in_place
  if [ "$DRY" = 1 ]; then
    start "$(pull_policy always)"
    return
  fi
  # Downloaded while the current version still runs: without the images nothing stops.
  if [ "$(pull_policy always)" = always ]; then
    step "Downloading $VERSION_CHOSEN"
    if ! dc pull --quiet; then
      put_files_back
      rm -f "$KEEP_DUMP"
      die "could not download $VERSION_CHOSEN; nothing was changed and $from still runs"
    fi
    quiet_down update "$VERSION_CHOSEN"
  fi
  if ! bring_up missing 300; then
    go_back "$from" "$before"
    rm -f "$KEEP_DUMP"
    die "$VERSION_CHOSEN did not start here, so $from runs again with your data as it was before the update"
  fi
  rm -f "$KEEP_DUMP" "$ENV_FILE.before-$STAMP"
  tidy_images
  if without_containers; then tidy_folders; fi
  ok "$(project) now runs $VERSION_CHOSEN"
}

cmd_status() {
  need_installed
  step "Bragnan in $DIR (project $(project), version $(env_get BRAGNAN_VERSION))"
  dc ps
  if [ -n "$(dc ps -q api 2>/dev/null)" ]; then
    step "Instance doctor"
    dc exec -T api bragnan doctor || warn "the doctor found a critical problem"
  else
    warn "the API is not running: ./install.sh install starts it"
  fi
  [ -z "$(env_get BRAGNAN_WAY_IN)" ] || way_in_says
}

cmd_uninstall() {
  need_installed
  if without_containers; then
    step "Removing the services of $(project)"
    say "  The data stays: the database, the files and the keys are in $DIR."
  else
    step "Removing the containers of $(project)"
    say "  The data stays: the database, the files and the keys are in volumes and in $DIR."
  fi
  confirm "Stop and remove what runs of Bragnan?" || [ "$DRY" = 1 ] || die "nothing was changed"
  run dc down --remove-orphans
  [ "$DRY" = 1 ] && return
  if on_podman; then forget_unit "$(project)-containers.service"; fi
  if without_containers; then ok "services removed; data kept"; else ok "containers removed; data kept"; fi
  say ""
  say "  To install again with the same data: $DIR/install.sh install"
  say "  To delete the data for good (there is no undo; back it up first):"
  local v
  for v in $(docker volume ls -q --filter "label=com.docker.compose.project=$(project)"); do
    say "    $(engine_command) volume rm $v"
  done
  local workshops
  workshops="$(docker volume ls -q --filter "label=bragnan.sandbox=workshop")"
  if [ -n "$workshops" ]; then
    say "    Workshops (the software people's assistants installed). If this server runs another"
    say "    Bragnan, some of these are its own:"
    for v in $workshops; do say "    $(engine_command) volume rm $v"; done
  fi
  say "    rm -rf $DIR"
  if without_containers; then say "    for account in bragnan bragnan-db bragnan-web; do userdel \$account; done   # unless another Bragnan runs here"; fi
}

# Bragnan runs from a platform's template (Coolify, Dokploy): what the template cannot do on the
# server itself, for the code sandbox. Changes nothing of the platform or of Bragnan.
cmd_host() {
  [ "$(uname -s)" = Linux ] || die "the code sandbox needs Linux"
  on_podman && die "Coolify and Dokploy run on Docker, and this server has Podman only"
  have docker || die "Docker is not installed here: install the platform first"
  docker info >/dev/null 2>&1 || die "$(engine_name) does not answer this user: run this as root (sudo)"
  step "The code sandbox on this server"
  if [ "$NO_GVISOR" = 1 ]; then
    warn "without gVisor (--no-gvisor), programs share this server's kernel"
  elif install_gvisor; then
    ok "gVisor (runsc) is installed, and a container really started with it"
  elif [ "$DRY" = 1 ]; then
    :
  else
    warn "gVisor does not work here: $GVISOR_WHY"
    gvisor_by_hand "$SCRIPT_PATH host --sandbox --install-deps"
    die "the code sandbox needs gVisor (or --no-gvisor, which is weaker)"
  fi
  say ""
  say "  On the platform, in Bragnan's environment variables:"
  say "    COMPOSE_PROFILES=sandbox      (added to the others, with commas between them)"
  say "    BRAGNAN_DOCKER_GID=$(docker_gid)"
  [ "$NO_GVISOR" = 0 ] || say "    BRAGNAN_SANDBOX_RUNTIME=runc"
  say "  then deploy again. Bragnan shows the Code sandbox in Administration, Health."
}

# ---------------------------------------------------------------------------------------------
# This server runs programs for a Bragnan on another one (docs/operations/sandbox-machines.md, ADR-0209)

MACHINE_CONTAINER=bragnan-sandbox-machine
MACHINE_PORT=8443
# Where the container has the token, the certificate and its key.
MACHINE_INSIDE=/var/lib/bragnan-machine

machine_is_there() { docker container inspect "$MACHINE_CONTAINER" >/dev/null 2>&1; }

machine_remove() {
  step "Removing the sandbox of this machine"
  machine_is_there || die "no such container here: $MACHINE_CONTAINER"
  confirm "Stop it? What runs in it stops too." || [ "$DRY" = 1 ] || die "nothing was changed"
  # It stops its programs, browsers and workshops first.
  run docker stop --time 30 "$MACHINE_CONTAINER" >/dev/null
  run docker rm "$MACHINE_CONTAINER" >/dev/null
  [ "$DRY" = 1 ] && return
  forget_unit "$MACHINE_CONTAINER.service"
  ok "stopped, and its container is removed"
  say ""
  say "  Remove it in Bragnan too: Administration, Instance, Other machines."
  say "  What stays here, and how to delete it:"
  say "    its code             rm -rf $DIR"
  say "    the images it used   $(engine_command) image ls | grep bragnan-"
  local v
  for v in $(docker volume ls -q --filter "label=bragnan.sandbox=workshop"); do say "    a workshop           $(engine_command) volume rm $v"; done
}

machine_address() { # one the other server may reach, as a first answer
  ask_outside_v4
  local a
  a="$(public_v4)"
  [ -n "$a" ] || a="$(local_addresses | head -n 1)"
  printf '%s' "$a"
}

machine_run() { # what every run of its image has
  docker run --log-driver json-file --log-opt max-size=10m --log-opt max-file=5 --read-only --tmpfs /tmp \
    --cap-drop ALL --security-opt no-new-privileges:true --memory 256m --pids-limit 128 \
    -v "$DIR/identity:$MACHINE_INSIDE" -e "BRAGNAN_SANDBOX_MACHINE_DIR=$MACHINE_INSIDE" "$@"
}

cmd_machine() {
  [ "$(uname -s)" = Linux ] || die "the sandbox needs Linux"
  if [ "$MACHINE_ACTION" = remove ]; then
    docker info >/dev/null 2>&1 || die "$(engine_name) does not answer this user: run this as root (sudo)"
    machine_remove
    return
  fi
  ensure_docker
  [ "$PROBLEMS" = 0 ] || exit 1
  [ "$DRY" = 1 ] || docker info >/dev/null 2>&1 || die "$(engine_name) does not answer this user: run this as root (sudo)"

  step "The sandbox of this machine"
  local name="${MACHINE_NAME:-$(env_get NAME)}" address="${MACHINE_ADDRESS:-$(env_get ADDRESS)}" port runtime prefix image code
  if [ -z "$name" ]; then
    name="$(hostname 2>/dev/null || echo machine)"
    ! can_ask || { ask "  What administrators call this machine" "$name"; name="$REPLY"; }
  fi
  if [ -z "$address" ]; then
    can_ask || die "where does the other server reach this machine? Give --address HOST[:PORT]"
    say "  The server where Bragnan runs has to reach this machine: a public address, or one of a"
    say "  private network they share, which is better."
    ask "  Address of this machine" "$(machine_address)"
    address="$REPLY"
  fi
  [[ "$address" =~ ^(\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9.-]+)(:[0-9]{1,5})?$ ]] ||
    die "--address is a host name or an address, with a port or not: 203.0.113.7, big.example.com:9443, [2001:db8::7]"
  case "$address" in *]) port="$MACHINE_PORT" ;; *:*) port="${address##*:}" ;; *) port="$MACHINE_PORT" ;; esac
  machine_is_there || ! port_busy "$port" || die "something else already listens on port $port: give another one, --address HOST:PORT"

  if [ "$NO_GVISOR" = 1 ]; then
    runtime=runc
    warn "without gVisor (--no-gvisor), programs share this server's kernel"
  elif [ "$(env_get RUNTIME)" = runc ] && ! gvisor_ready; then
    runtime=runc
    warn "gVisor is not installed: programs share this server's kernel, as chosen before"
  elif install_gvisor; then
    runtime=runsc
    ok "gVisor (runsc) is installed, and a container really started with it"
  elif [ "$DRY" = 1 ]; then
    runtime=runsc
  else
    warn "gVisor does not work here: $GVISOR_WHY"
    gvisor_by_hand "$SCRIPT_PATH machine --install-deps"
    die "the sandbox needs gVisor (or --no-gvisor, which is weaker)"
  fi

  VERSION_CHOSEN="$VERSION"
  if [ -z "$VERSION_CHOSEN" ] && ! placeholder "$INSTALLER_VERSION"; then VERSION_CHOSEN="$INSTALLER_VERSION"; fi
  VERSION_CHOSEN="${VERSION_CHOSEN:-$(env_get VERSION)}"
  VERSION_CHOSEN="${VERSION_CHOSEN:-latest}"
  prefix="$IMAGE_PREFIX"
  [ -n "$prefix" ] || prefix="$(env_get IMAGES)"
  if [ -z "$prefix" ] && ! placeholder "$IMAGE_PREFIX_DEFAULT"; then prefix="$IMAGE_PREFIX_DEFAULT"; fi
  image="${SERVER_IMAGE:-$(env_get SERVER_IMAGE)}"
  [ -n "$prefix$image" ] || die "where are the images? Give --image-prefix ghcr.io/<owner>"
  prefix="${prefix%/}"
  image="${image:-$prefix/bragnan-server}"

  run mkdir -p "$DIR" "$DIR/identity"
  if [ "$DRY" = 0 ]; then
    chmod 700 "$DIR"
    [ -f "$ENV_FILE" ] || : >"$ENV_FILE"
    [ "$SCRIPT_PATH" = "$DIR/install.sh" ] || install -m 700 "$SCRIPT_PATH" "$DIR/install.sh"
  fi
  local kept
  for kept in "BRAGNAN_ENGINE=$ENGINE" "NAME=$name" "ADDRESS=$address" "RUNTIME=$runtime" "VERSION=$VERSION_CHOSEN" "IMAGES=$prefix"; do
    env_put "${kept%%=*}" "${kept#*=}"
  done
  [ -z "$SERVER_IMAGE" ] || env_put SERVER_IMAGE "$SERVER_IMAGE"
  [ -z "$BIND" ] || env_put BIND "$BIND"
  local at="${BIND:-$(env_get BIND)}"
  case "$at" in *:*) at="[${at//[\[\]]/}]" ;; esac

  if [ "$(pull_policy always)" = always ]; then
    run docker pull -q "$image:$VERSION_CHOSEN" >/dev/null || die "the image could not be downloaded; nothing was changed on this machine"
  fi
  if [ "$DRY" = 1 ]; then
    info "would make its code, then start $MACHINE_CONTAINER on port $port, and print the code"
    return
  fi
  helper -v "$DIR/identity:/s" --entrypoint chown "$image:$VERSION_CHOSEN" "$MASTER_KEY_UID:$MASTER_KEY_UID" /s
  local -a again=()
  [ "$NEW_CODE" = 0 ] || again=(new)
  code="$(machine_run --rm --network none "$image:$VERSION_CHOSEN" bragnan-sandbox code "$name" "$address" "${again[@]}")" ||
    die "its code could not be made"

  if machine_is_there; then
    # What runs on it ends first: the other server then sends its programs elsewhere.
    docker stop --time 30 "$MACHINE_CONTAINER" >/dev/null 2>&1 || true
    docker rm "$MACHINE_CONTAINER" >/dev/null
  fi
  local socket restart=unless-stopped
  socket="$(docker_socket)"
  if on_podman; then restart="$PODMAN_RESTART"; fi
  if on_podman && [ "$runtime" = runsc ]; then socket="$SANDBOX_ENGINE_SOCKET"; fi
  machine_run -d --name "$MACHINE_CONTAINER" --restart "$restart" \
    -p "${at:+$at:}$port:$MACHINE_PORT" --group-add "$(docker_gid)" \
    -v "$socket:/var/run/docker.sock" \
    -e "BRAGNAN_SANDBOX_RUNTIME=$runtime" \
    -e "BRAGNAN_SANDBOX_IMAGE=$prefix/bragnan-sandbox-runtime:$VERSION_CHOSEN" \
    -e "BRAGNAN_SANDBOX_BUILD_IMAGE=$prefix/bragnan-sandbox-build:$VERSION_CHOSEN" \
    -e "BRAGNAN_SANDBOX_BROWSER_IMAGE=$prefix/bragnan-sandbox-browser:$VERSION_CHOSEN" \
    -e "BRAGNAN_SANDBOX_WORKSHOP_IMAGE=$prefix/bragnan-sandbox-workshop:$VERSION_CHOSEN" \
    -e "BRAGNAN_SANDBOX_EGRESS_ALLOW=*" -e BRAGNAN_LOG_FORMAT=json \
    --health-cmd "bragnan-sandbox check" --health-interval 15s --health-timeout 5s \
    --health-start-period 120s --health-retries 5 \
    "$image:$VERSION_CHOSEN" bragnan-sandbox >/dev/null || die "its container did not start"

  local state="" _
  info "it starts, and downloads its image the first time"
  for _ in $(seq 1 120); do
    state="$(docker inspect --format '{{.State.Status}} {{.State.Health.Status}}' "$MACHINE_CONTAINER" 2>/dev/null || true)"
    case "$state" in "running healthy" | exited* | restarting*) break ;; esac
    sleep 2
  done
  if [ "$state" != "running healthy" ]; then
    docker logs --tail 5 "$MACHINE_CONTAINER" 2>&1 | sed 's/^/    /' >&2 || true
    die "the sandbox does not start (${state:-no container}); its log: $(engine_command) logs $MACHINE_CONTAINER"
  fi
  start_with_the_machine "$MACHINE_CONTAINER" "name=$MACHINE_CONTAINER"
  ok "it runs, and starts again with this machine"
  say ""
  say "  In Bragnan: Administration, Instance, Other machines, Add a machine. Paste this code, whole:"
  say ""
  say "$code"
  say ""
  say "  Whoever has it can run programs here: give it to nobody else. This command shows it again."
  say "  The server of Bragnan has to reach $address on port $port (TCP). Let only that server in:"
  say "  docs/operations/sandbox-machines.md, The firewall."
}

choose_engine
case "$CMD" in
  check) cmd_check ;;
  machine) cmd_machine ;;
  host) cmd_host ;;
  install) cmd_install ;;
  update) cmd_update ;;
  restart) cmd_restart ;;
  work) cmd_work ;;
  backup) do_backup "" ;;
  restore) do_restore ;;
  component) cmd_component ;;
  memory) cmd_memory ;;
  main-domain) cmd_main_domain ;;
  way-in) cmd_way_in ;;
  terminal) cmd_terminal ;;
  status) cmd_status ;;
  setup-link) need_installed; setup_link ;;
  uninstall) cmd_uninstall ;;
esac
exit 0
}
