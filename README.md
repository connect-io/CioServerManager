# CIO Server Manager

Application de bureau légère (Tauri 2 + React + Rust) pour **surveiller, configurer, démarrer, arrêter et redémarrer** des services locaux depuis une interface unique :

- **4D**, en version **4D Server** ou **4D monoposte** (plusieurs instances, v19 R4 et versions ultérieures)
- **Nginx** (installation manuelle, Homebrew, Windows)
- **Node.js** (plusieurs applications : `node`, `npm`, `pnpm`, `yarn`, Next.js…)
- **PostgreSQL** (module facultatif)

Plateformes : Windows 10/11, Windows Server, macOS Intel et Apple Silicon.

L'application est indépendante des services : la fermer ne les arrête pas (sauf option explicite), et elle **détecte les instances démarrées en dehors d'elle**.

---

## Sommaire

1. [Fonctionnalités](#fonctionnalités)
2. [Installation](#installation)
3. [Architecture](#architecture)
4. [Sécurité et fiabilité](#sécurité-et-fiabilité)
5. [Détails par service](#détails-par-service)
6. [Développement](#développement)
7. [Compilation et installateurs](#compilation-et-installateurs)
8. [Tests](#tests)
9. [Configuration et fichiers](#configuration-et-fichiers)
10. [Limites connues](#limites-connues)

---

## Fonctionnalités

| Domaine | Fonctionnalités |
|---|---|
| Tableau de bord | Cartes ou tableau ; statut temps réel (vert démarré, gris arrêté, orange opération en cours, rouge erreur) ; disponibilité réelle (opérationnel / ne répond pas) ; PID et nombre de processus ; ports configurés et réellement ouverts ; IP d'écoute ; temps de fonctionnement ; CPU et RAM (arborescence de processus) ; date du dernier démarrage ; boutons Démarrer, Arrêter, Redémarrer, Configuration, Logs ; synthèse CPU/RAM globale |
| Orchestration | Tout démarrer, tout arrêter, tout redémarrer ; ordre de démarrage ; dépendances (avec détection des cycles) ; démarrage automatique au lancement ; plusieurs instances par type ; activation et désactivation par service et du module PostgreSQL |
| Détection | Instances lancées hors de l'application, ré-adoption après redémarrage de l'application, processus similaires non identifiés (affichés, jamais arrêtés) |
| Ports | Moniteur de tous les sockets TCP en écoute avec le processus propriétaire ; conflits (port configuré deux fois, ou occupé par un processus étranger) ; « quel processus occupe ce port ? » ; vérification avant chaque démarrage |
| Logs | Console temps réel (stdout/stderr capturés + fichiers de logs des services) ; filtres par service et par niveau ; recherche ; pause ; copie ; export ; rotation ; erreurs en couleur |
| Historique | Démarrages, arrêts, plantages, détections, modifications de configuration (persisté dans `events.jsonl`) |
| Interface | Entièrement en français ; thème clair, sombre ou système ; barre latérale ; page par service ; icône dans la barre des menus (macOS) ou la zone de notification (Windows) ; réduction dans la zone de notification sans arrêter les services ; notifications système |
| Configuration | JSON local enregistré automatiquement, avec sauvegarde de chaque version (20 dernières) ; restauration ; import et export (sans données sensibles) ; profils développement, test et production ; validation des chemins en direct |
| Système | Lancement à l'ouverture de session ; services Homebrew, launchd et Windows ; élévation de privilèges uniquement pour un service Windows qui l'exige |

## Installation

### Obtenir les installateurs

| Fichier | Système |
|---|---|
| `CIO Server Manager_<version>_aarch64.dmg` | macOS Apple Silicon (M1, M2, M3, M4…) |
| `CIO Server Manager_<version>_x64.dmg` | macOS Intel |
| `CIO Server Manager_<version>_universal.dmg` | macOS Intel et Apple Silicon (si compilé en universel) |
| `CIO Server Manager_<version>_x64-setup.exe` | Windows 10/11 et Windows Server : installation pour l'utilisateur courant, **sans droits administrateur** |
| `CIO Server Manager_<version>_x64_fr-FR.msi` | Windows : déploiement géré (GPO, Intune, SCCM…) |

Trois façons de les obtenir :

- **GitHub Actions** : après un push sur `main`, ouvrez l'onglet **Actions**, puis le dernier run du workflow **Build**. Téléchargez l'artefact correspondant à votre système, en bas de page :
  - `cio-server-manager-aarch64-apple-darwin` ;
  - `cio-server-manager-x86_64-apple-darwin` ;
  - `cio-server-manager-x86_64-pc-windows-msvc`.
- **Release GitHub** : poussez un tag, par exemple `git tag v0.1.0 && git push --tags`. Une release en brouillon est créée avec le `.dmg`, le `.exe` et le `.msi`. Il reste à la publier depuis l'onglet **Releases**.
- **Compilation locale** : voir [Compilation et installateurs](#compilation-et-installateurs). Un installateur Windows ne peut être produit que sous Windows (ou par la CI).

### macOS

1. Ouvrez le fichier `.dmg` qui correspond à votre Mac. En cas de doute : menu Apple → **À propos de ce Mac** → « Puce Apple » ou « Processeur Intel ».
2. Glissez **CIO Server Manager** dans le dossier **Applications**, puis éjectez le disque.
3. Lancez l'application depuis le Launchpad, Spotlight ou le dossier Applications.

**Premier lancement d'une version non signée.** macOS (Gatekeeper) bloque les applications téléchargées qui ne sont ni signées ni notarisées par Apple :

1. Lancez l'application une première fois. macOS affiche un message de blocage : fermez-le.
2. Ouvrez **Réglages Système → Confidentialité et sécurité**.
3. En bas, à côté de la mention « CIO Server Manager a été bloquée », cliquez sur **Ouvrir quand même**, puis confirmez.

C'est à faire une seule fois. Sur macOS 14 et antérieurs, un clic droit sur l'application → **Ouvrir** suffit également.

Une application compilée sur le Mac qui l'utilise n'est pas concernée. Vous pouvez aussi l'installer directement :

```bash
cp -R "src-tauri/target/release/bundle/macos/CIO Server Manager.app" /Applications/
```

Pour supprimer cet avertissement lors de la diffusion, il faut signer et notariser l'application avec un compte Apple Developer (voir [Compilation et installateurs](#compilation-et-installateurs)).

**Autorisations éventuelles** : macOS peut demander l'autorisation d'envoyer des notifications. Au premier arrêt propre d'une instance 4D Server, il peut aussi demander l'autorisation de contrôler d'autres applications (Automatisation) : acceptez-la pour permettre la demande « Quitter ».

### Windows

1. Lancez `CIO Server Manager_<version>_x64-setup.exe` (recommandé) ou le `.msi`.
2. **SmartScreen** : si Windows affiche « Windows a protégé votre ordinateur », cliquez sur **Informations complémentaires**, puis **Exécuter quand même**. Ce message apparaît tant que l'installateur n'est pas signé avec un certificat de signature de code.
3. Suivez l'assistant, en français. L'installateur `.exe` installe l'application pour l'utilisateur courant, sans élévation.
4. L'application est accessible depuis le menu Démarrer.

**WebView2.** L'interface utilise Microsoft Edge WebView2 :
- Il est déjà présent sur Windows 10 (versions récentes) et Windows 11.
- Sur **Windows Server**, il peut être absent. L'installateur `.exe` le télécharge alors automatiquement, ce qui demande un accès Internet pendant l'installation.
- Sur un serveur sans Internet, installez d'abord le « WebView2 Runtime » autonome (*Evergreen Standalone Installer*), téléchargé depuis le site de Microsoft.

**Pare-feu** : l'application elle-même n'ouvre aucun port. Les éventuelles demandes du pare-feu Windows concernent les services administrés (4D Server, Nginx, Node.js…) au moment de leur premier démarrage.

### Premiers pas

1. Au premier lancement, la configuration est vide. Cliquez sur **Ajouter un service** et choisissez 4D Server, 4D monoposte, Nginx, Node.js ou PostgreSQL. Vous pouvez aussi importer une configuration complète (**Paramètres → Importer**), par exemple [exemples/anacom-macos.json](exemples/anacom-macos.json). Des chemins détectés sur la machine sont proposés sous les champs, et un bouton permet d'ouvrir le sélecteur de fichiers natif.
2. Dans **Paramètres**, vous pouvez :
   - choisir le profil (développement, test, production) ;
   - activer le **module PostgreSQL** ;
   - activer **Lancer l'application à l'ouverture de session** ;
   - choisir le thème.
3. Fermer la fenêtre réduit l'application dans la barre des menus (macOS) ou la zone de notification (Windows), sans arrêter les services. Pour quitter réellement l'application, utilisez **Quitter** dans le menu de son icône.

### Mise à jour et désinstallation

- **Mise à jour** : l'application recherche les nouvelles versions au lancement (option désactivable) et via **Paramètres → Mises à jour**. L'installation se fait sur confirmation : téléchargement, vérification de la signature, installation puis redémarrage. Les services ne sont pas arrêtés, sauf si l'option « Arrêter les services en quittant l'application » est active. Vous pouvez aussi installer la nouvelle version par-dessus l'ancienne. Dans les deux cas, la configuration est conservée, car elle est stockée dans le dossier de données, en dehors de l'application.
- **Désinstallation sous macOS** : quittez l'application, puis supprimez `CIO Server Manager.app` du dossier Applications.
- **Désinstallation sous Windows** : **Paramètres → Applications → Applications installées → CIO Server Manager → Désinstaller**.
- **Suppression complète** : supprimez aussi le dossier de données (voir [Configuration et fichiers](#configuration-et-fichiers)) et, si vous en avez enregistré, les mots de passe « fr.cio.server-manager » :
  - sous macOS : application **Trousseaux d'accès** ;
  - sous Windows : **Gestionnaire d'identification → Informations d'identification Windows**.
- Si l'option « Lancer l'application à l'ouverture de session » était active, désactivez-la avant la désinstallation.
- Les services administrés (4D Server, Nginx, Node.js, PostgreSQL) ne sont ni arrêtés ni désinstallés.

## Architecture

```
.
├── src/                          Interface React + TypeScript + Tailwind
│   ├── api/                      types.ts (miroir des types Rust), client.ts (appels invoke typés)
│   ├── lib/                      store.tsx (état global + événements temps réel), format.ts
│   ├── components/               ui.tsx, Sidebar, Status, ServiceActions, LogConsole
│   └── pages/                    Dashboard, ServicePage, ServiceEditor, Settings, OtherPages (logs, ports, historique)
├── src-tauri/
│   ├── src/
│   │   ├── lib.rs                Point d'entrée Tauri : plugins, zone de notification, fenêtre, commandes
│   │   ├── commands.rs           Commandes exposées à l'interface (entrées validées côté Rust)
│   │   ├── manager.rs            Orchestrateur : états, surveillance, démarrage/arrêt, dépendances, conflits, événements
│   │   ├── config.rs             Modèle JSON, profils, sauvegardes, export sans données sensibles
│   │   ├── sysmon.rs             Processus (sysinfo) et sockets en écoute (netstat2) : données réelles uniquement
│   │   ├── health.rs             Vérifications TCP et HTTP(S), analyse des fichiers .env
│   │   ├── logs.rs               Suivi de fichiers, tampon circulaire, niveaux, rotation copie-troncature
│   │   ├── secrets.rs            Trousseau macOS / Gestionnaire d'identifiants Windows
│   │   ├── detect.rs             Suggestions d'installations (Homebrew, nvm, /Applications, Program Files…)
│   │   ├── platform/             Couche d'abstraction système
│   │   │   ├── mod.rs            Commandes natives, délais, chemins, ouverture, services système
│   │   │   ├── unix.rs           Signaux, groupes de processus
│   │   │   ├── macos.rs          Bundles .app, « Quitter » ciblé par PID, launchd, lsof, zombies
│   │   │   └── windows.rs        CTRL_BREAK, taskkill, sc.exe + élévation UAC ponctuelle, version de fichier
│   │   └── services/             Un adaptateur par type de service (trait ServiceAdapter)
│   │       ├── fourd.rs  nginx.rs  node.rs  postgres.rs
│   ├── tests/integration.rs      Tests avec de vrais processus node / nginx / PostgreSQL
│   ├── capabilities/default.json Permissions Tauri minimales
│   └── tauri.conf.json           Fenêtre, CSP, cibles d'installation
└── .github/workflows/build.yml   CI : tests + bundles macOS (arm64, x64) et Windows
```

**Flux de données.** Un thread de surveillance (intervalle réglable, 2 s par défaut) rafraîchit la table des processus et des sockets, réconcilie l'état de chaque service, lance les vérifications de disponibilité dans des threads courts, puis émet un événement `overview` vers l'interface. Un second thread suit les fichiers de logs toutes les 500 ms et émet des lots `logs`. L'interface n'interroge pas en boucle : elle écoute ces événements.

**Ajouter un type de service.**
1. Ajoutez une variante dans `config::ServiceSettings`.
2. Implémentez `services::ServiceAdapter`, qui couvre la validation, la commande de lancement, la méthode d'arrêt, l'identification des processus, les ports, la vérification, les logs, la version et les dossiers.
3. Enregistrez l'adaptateur dans `services::adapter()`.
4. Côté interface, ajoutez le type dans `api/types.ts` et un formulaire dans `ServiceEditor.tsx`.

**Machine d'états.** `stopped → starting → running` ; `running → stopping → stopped`. Tout état peut passer à `error` (échec de lancement, plantage, arrêt non confirmé dans le délai). La **disponibilité** (`healthy` / `unhealthy` / `unknown`) est distincte de l'exécution : un service peut être « Démarré » sans être « Opérationnel ».

## Sécurité et fiabilité

- **Aucun shell.** Chaque commande est lancée avec `std::process::Command` et des arguments séparés. Les commandes Node sont découpées puis limitées à `node`, `npm`, `npx`, `pnpm`, `yarn` et `bun`, et les opérateurs de shell sont refusés. Les noms de services système sont filtrés.
- **Identification avant tout arrêt.** Le PID est revérifié juste avant l'envoi du signal : même heure de démarrage (protection contre la réutilisation des PID) et, pour un processus non lancé par l'application, identification *certaine* par l'adaptateur (exécutable + structure/données pour 4D, `nginx.pid` ou `nginx.conf` pour Nginx, `postmaster.pid` pour PostgreSQL, dossier + port pour Node). Un processus seulement « probable » est affiché mais **jamais arrêté**.
- **Arrêt propre d'abord.** L'arrêt forcé n'est proposé qu'après l'échec de l'arrêt propre dans le délai configuré. Il demande une confirmation explicite, contrôlée aussi côté Rust (`confirmed: true`). Pour 4D et PostgreSQL, il faut en plus saisir `FORCER`.
- **Pas de démarrages multiples.** L'état est vérifié et réservé de façon atomique, et toute instance déjà présente sur la machine est détectée.
- **Conflits de ports** vérifiés avant chaque démarrage. Le test de configuration Nginx est exécuté avant chaque démarrage et chaque rechargement.
- **Aucune modification automatique** des fichiers de configuration des services. L'application se contente de les ouvrir dans un éditeur.
- **Mots de passe** stockés uniquement dans le trousseau du système (crate `keyring`). Les variables d'environnement sensibles (`PASSWORD`, `TOKEN`, `KEY`…) sont exclues des exports.
- **Permissions Tauri minimales** : événements et sélecteurs de fichiers natifs. Ouverture d'URL, de dossiers et de l'éditeur, signaux et lancements passent par des commandes Rust qui valident leurs entrées (seules les URL `http(s)://` sont acceptées). Une CSP stricte est appliquée.
- **Fermeture de l'application** : les services ne sont pas arrêtés, sauf si l'option « Arrêter les services en quittant » est activée.
- **Pas de droits administrateur permanents.** L'élévation (UAC) n'est demandée que pour piloter un service Windows qui l'exige, et uniquement pour cette commande.

## Détails par service

### 4D Server et 4D monoposte

Chaque service 4D a une **édition** (champ `edition` du JSON) :

| Édition | Valeur JSON | Application macOS | Application Windows |
|---|---|---|---|
| 4D Server | `"server"` (ou `"serveur"`) | `4D Server.app` | `4D Server.exe` |
| 4D monoposte | `"standalone"` (ou `"monoposte"`) | `4D.app` | `4D.exe` |

- Dans le formulaire, l'édition se choisit en haut de la section 4D. Elle est aussi déduite automatiquement de l'application choisie. Sous macOS, changer d'édition remplace `4D Server.app` par `4D.app` dans le même dossier, et inversement.
- Les deux éditions acceptent la même ligne de commande. 4D monoposte n'a pas de serveur d'application : son port est ignoré.
- L'identification des processus tient compte de l'édition : un service 4D monoposte ne reconnaît jamais un processus 4D Server, et inversement. Une application qui ne correspond pas à l'édition est refusée à la validation.
- Une même base ne peut pas être ouverte par les deux éditions en même temps. Pour garder les deux dans un profil, désactivez celle qui n'est pas utilisée (`"enabled": false`), comme dans [exemples/anacom-macos.json](exemples/anacom-macos.json).

#### Mode de lancement : application ou service

Chaque service 4D a un **mode de lancement** (champ `launchMode` du JSON), choisi dans le formulaire juste sous l'édition :

| | Application (`"application"`, défaut) | Service (`"service"`) |
|---|---|---|
| Qui lance 4D | CIO Server Manager | macOS : `launchd` · Windows : le gestionnaire de services |
| Démarrage automatique | non | macOS : à l'ouverture de session (option) · Windows : au démarrage de la machine, avant toute session |
| Relance après un plantage | non | macOS : option · Windows : réglages du service |
| Droits administrateur | non | macOS : non · Windows : pour enregistrer le service |

**macOS** : 4D ne propose pas de mode service. CIO Server Manager crée donc un agent `launchd` (`~/Library/LaunchAgents/fr.cio.servermanager.4d.<id>.plist`) avec la même ligne de commande documentée, en arguments séparés. Comportement :
- L'agent est créé ou mis à jour à l'enregistrement du service. Il est supprimé quand le service repasse en mode application, est désactivé ou supprimé, sauf si 4D tourne encore.
- Options (`service` dans le JSON) : `runAtLogin` démarre 4D à l'ouverture de session, même si CIO Server Manager est fermé. `restartOnCrash` relance 4D après une fin anormale ; une fermeture normale n'est jamais relancée.
- **Démarrer**, **Arrêter** et **Redémarrer** fonctionnent comme en mode application. L'arrêt reste l'arrêt propre de 4D (« Quitter » ou URL d'arrêt), jamais un signal envoyé par `launchd`. Un arrêt forcé décharge d'abord l'agent pour éviter une relance immédiate.
- Un démarrage avant toute ouverture de session demanderait un démon système, donc des droits administrateur permanents. Ce n'est volontairement pas proposé.

**Windows** (documentation 4D, [Enregistrer comme service](https://developer.4d.com/docs/fr/server/service)) :
- Seul **4D Server** peut devenir un service. Ouvrez la base avec 4D Server lancé en administrateur, puis menu **Fichier → Enregistrer l'application comme un Service**.
- Dans le formulaire, choisissez ensuite ce service parmi les services 4D détectés (`windowsServiceName` dans le JSON). Démarrage et arrêt passent par le gestionnaire de services ; l'élévation UAC est demandée seulement si nécessaire.
- Un 4D Server lancé comme service est implicitement headless. Il utilise par défaut le compte « Système local » : pour imprimer ou accéder à des volumes réseau, changez le compte dans Services → Propriétés → Connexion.
- 4D monoposte ne peut pas être un service Windows : la validation le refuse.

```json
"settings": {
  "edition": "standalone",
  "launchMode": "service",
  "service": { "runAtLogin": true, "restartOnCrash": true, "windowsServiceName": "" },
  "executablePath": "/Applications/4D 21.2/4D.app",
  "...": "..."
}
```

Arguments vérifiés dans la documentation officielle ([developer.4d.com/docs/Admin/cli](https://developer.4d.com/docs/Admin/cli), pages v19, v20 et 21) :

```
<applicationPath> [--project] [<projectPath | packagePath | 4dlinkPath> [--data <dataPath>]]
  [--opening-mode interpreted | compiled] [--create-data] [--user-param <chaîne>] [--headless]
  [--dataless] [--webadmin-settings-file] [--webadmin-access-key] [--webadmin-auto-start] [--webadmin-store-settings]
  v20+ : [--utility] [--skip-onstartup] [--startup-method <méthode>]
```

- `.4DProject` et `.4DLink` : `--project <chemin>`. `.4DB`, `.4DC` et `.4dbase` : chemin positionnel. `--data <.4DD>` si renseigné.
- La version (saisie ou lue dans le bundle ou l'exécutable) détermine les options autorisées. `--skip-onstartup` et `--startup-method` sont refusés pour v19. Une option absente de la documentation déclenche un avertissement. `--utility`, `--version` et `--help` sont refusés, car ils sont incompatibles avec un serveur administré.
- macOS : le binaire interne du bundle (`4D Server.app/Contents/MacOS/4D Server`) est lancé directement. La documentation le permet, et cela donne le PID et stderr.
- **Ports** : les ports 4D (serveur d'application, SQL, Web HTTP/HTTPS) sont définis dans les Propriétés de la structure, et aucune option de ligne de commande ne les modifie. Ceux saisis dans l'application servent à la surveillance et à la détection de conflits.
- **Arrêt propre** : aucune option de ligne de commande ne permet de quitter 4D Server. Ordre suivi :
  1. Si une **URL d'arrêt** est configurée, l'application l'appelle. Il s'agit d'une méthode de votre base qui exécute `QUIT 4D`, ce qui est recommandé, voire indispensable en mode `--headless`.
  2. Sinon, ou en cas d'échec, une demande « Quitter » est envoyée : sous macOS, `NSRunningApplication.terminate` ciblé par PID ; sous Windows, `WM_CLOSE`.
  3. Si l'arrêt n'est pas confirmé dans le délai (120 s par défaut), le service passe en erreur et l'arrêt forcé est proposé, avec confirmation.
- Logs : sorties capturées et dossiers `Logs/` de la base et des données (les plus récents).

### Nginx

- Commandes : `nginx [-p préfixe] [-c nginx.conf] -t | -s quit | -s reload | -v`.
- `-t` est exécuté avant chaque démarrage et chaque rechargement ; si la configuration est invalide, rien n'est appliqué.
- Sous Unix, Nginx passe en arrière-plan : le PID suivi est celui du processus maître, lu dans le fichier PID (directive `pid`, `<logs>/nginx.pid`, préfixe, Homebrew `…/var/run/nginx.pid`). Sous Windows, le répertoire de travail est le dossier d'installation.
- Logs `access.log` et `error.log` suivis en temps réel. Le fichier de configuration peut être ouvert dans l'éditeur choisi.

### Node.js

- Commandes : `node server.js`, `npm run start`, `npm run dev`, `npm run start:prod`, `pnpm start`, `yarn start`…
- `npm`, `pnpm` et `yarn` sont recherchés à côté de l'exécutable `node` choisi, et ce dossier passe en tête du `PATH` pour que les scripts utilisent la même version de Node.
- Variables : `NODE_ENV` (selon le mode), `PORT` (port configuré, prioritaire), fichier `.env`, puis variables personnalisées.
- Projets Next.js détectés (`package.json`). Les scripts `npm` sont vérifiés.
- Arrêt de toute l'arborescence. Sous macOS : groupe de processus + `SIGTERM`. Sous Windows : `CTRL_BREAK` au groupe de processus, reçu comme `SIGBREAK` par Node.
- Redémarrage automatique après un plantage (nombre maximal configurable).

### PostgreSQL (module facultatif)

- `pg_ctl start -D <données> -l <log> -w [-o "-p <port>"]`.
- Arrêt : `pg_ctl stop -m fast` (arrêt propre). Arrêt forcé : `pg_ctl stop -m immediate`, après confirmation.
- Rechargement : `pg_ctl reload`.
- Disponibilité : TCP. Test de connexion : `pg_isready` et `psql -c "SELECT version();"`, avec le mot de passe lu dans le trousseau et transmis par `PGPASSWORD`, jamais écrit sur disque.
- Pour un PostgreSQL installé comme service Windows (installateur EDB) ou via `brew services`, utilisez la section « Gestion par le système » du service.

## Développement

Prérequis :

- **Node.js ≥ 18.18** (22 recommandé) et npm
- **Rust stable** ([rustup](https://rustup.rs) ou `brew install rustup && rustup default stable`)
- macOS : Xcode Command Line Tools
- Windows : Microsoft C++ Build Tools et WebView2 (préinstallé sur Windows 10/11 récents)

```bash
npm install
npm run tauri dev          # application en mode développement (rechargement à chaud)
```

Scripts utiles :

```bash
npm run typecheck          # vérification TypeScript
npm test                   # tests de l'interface (Vitest)
npm run test:rust          # tests Rust unitaires + intégration
npm run build              # bundle de l'interface (dist/)
```

## Compilation et installateurs

```bash
# macOS : .app et .dmg (architecture de la machine)
npm run tauri build -- --bundles app,dmg

# macOS universel (Intel + Apple Silicon)
rustup target add x86_64-apple-darwin aarch64-apple-darwin
npm run tauri build -- --target universal-apple-darwin --bundles app,dmg

# Windows : installateurs NSIS (.exe) et MSI
npm run tauri build -- --bundles nsis,msi
```

Résultats dans `src-tauri/target/<cible>/release/bundle/` (`macos/`, `dmg/`, `nsis/`, `msi/`).

**GitHub Actions** (`.github/workflows/build.yml`) :
1. Tests sur macOS et Windows.
2. Bundles macOS arm64 et x64 (`.app` et `.dmg`) et Windows x64 (`.exe` NSIS et `.msi`), publiés comme artefacts.
3. Sur un tag `v*`, création d'une release GitHub en brouillon (via `tauri-apps/tauri-action`). Elle contient les installateurs, les paquets de mise à jour signés (`.app.tar.gz`, `.exe` NSIS, avec leurs `.sig`) et `latest.json`.

### Mises à jour automatiques

L'application interroge `https://github.com/connect-io/CioServerManager/releases/latest/download/latest.json` (plugin `tauri-plugin-updater`). Chaque paquet est signé : l'application refuse tout paquet dont la signature ne correspond pas à la clé publique de `tauri.conf.json` (`plugins.updater.pubkey`).

- **Clé de signature** : `~/.tauri/cio-updater.key` (privée) et `cio-updater.key.pub` (publique). Conservez une copie de la clé privée et de son mot de passe dans un coffre. **Sans elle, les installations existantes ne pourront plus être mises à jour.**
- **Secrets GitHub** requis : `TAURI_SIGNING_PRIVATE_KEY` (contenu du fichier de clé privée) et `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
- **Publier une version** :
  1. Augmentez `version` dans `src-tauri/tauri.conf.json` (ainsi que dans `package.json` et `src-tauri/Cargo.toml`).
  2. `git tag vX.Y.Z && git push --tags`. La CI échoue si le tag ne correspond pas à la version.
  3. Relisez la release en brouillon, rédigez les notes (elles s'affichent dans l'application), puis publiez-la. Les clients ne voient la mise à jour qu'après la publication.
- **Compilation locale** : `createUpdaterArtifacts` exige la clé privée. Exportez `TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/cio-updater.key)"` et `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, ou ajoutez `--config '{"bundle":{"createUpdaterArtifacts":false}}'` à `tauri build`. C'est ce que fait `scripts/verify.sh` quand la clé n'est pas définie.
- **Windows** : la mise à jour passe par l'installeur NSIS (mode utilisateur courant, sans droits administrateur).
- **macOS** : sans signature Developer ID, macOS peut redemander l'accès au trousseau après une mise à jour. Renseignez les secrets `APPLE_*` pour signer et notariser.

**Prérequis pour compiler sous Windows** :
- Node.js 22 ;
- Rust (via [rustup.rs](https://rustup.rs)) ;
- **Visual Studio Build Tools**, avec la charge de travail « Développement Desktop en C++ ».

Ensuite :

```powershell
npm install
npm run tauri build -- --bundles nsis,msi
```

Les installateurs sont générés dans `src-tauri\target\release\bundle\nsis\` et `src-tauri\target\release\bundle\msi\`.

**Signature** :
- **macOS** : la signature et la notarisation s'activent en renseignant les secrets `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` et `APPLE_TEAM_ID` du dépôt. Il faut un compte Apple Developer.
- **Windows** : la signature demande un certificat de signature de code, à configurer dans `bundle.windows` de `tauri.conf.json`.

Sans signature, l'application s'installe quand même. Voir [Installation](#installation) pour le premier lancement.

## Tests

- **Rust, unitaires (27)** : configuration (aller-retour JSON, normalisation, export sans secrets, sauvegardes, traversée de répertoire), arguments 4D conformes à la documentation et options v20 refusées en v19, commandes Nginx et directive `pid`, liste blanche des commandes Node et fusion des variables, commandes `pg_ctl`, ordre de démarrage et cycles de dépendances, logs (niveaux, suivi, rotation), vérifications TCP et HTTP, sockets réels, chemins avec espaces et accents.
- **Rust, intégration (5)**, avec de **vrais processus** (chaque test est ignoré si l'outil est absent) :
  - **Node** : démarrage, état opérationnel, ports, logs, plantage avec redémarrage automatique, arrêt propre.
  - **Instance externe** : détection, refus d'un second démarrage, arrêt autorisé ; port occupé par un processus étranger, avec démarrage refusé et conflit signalé.
  - **Nginx** : test de configuration, démarrage en arrière-plan avec adoption du PID maître, rechargement, refus d'une configuration invalide, arrêt.
  - **PostgreSQL** : `initdb` temporaire, démarrage et arrêt.
  - **Dépendances** : démarrage groupé dans l'ordre.
- **Interface (Vitest)** : formatage, filtrage de la console de logs.

### Tout vérifier en une commande (macOS)

```bash
scripts/verify.sh            # TypeScript, Vitest, build Vite, rustfmt, clippy, tests Rust
scripts/verify.sh --windows  # + vérification de compilation pour Windows (sans machine Windows)
scripts/verify.sh --build    # + build release (.app/.dmg) et test de lancement de l'application
scripts/verify.sh --launchd  # + test réel d'un agent launchd (4D en mode service ; crée puis supprime un agent de test)
scripts/verify.sh --all --strict   # tout (y compris --launchd sous macOS) ; échoue si un test d'intégration a été ignoré
```

Le script choisit lui-même Node ≥ 18 (nvm) et Rust (rustup). Il affiche un résumé `OK` / `ÉCHEC` et enregistre le détail de chaque étape dans `.verify/<étape>.log`. Pour exécuter les 5 tests d'intégration : `brew install node nginx postgresql`.

## Configuration et fichiers

Dossier de l'application (`Paramètres → Dossier de l'application`) :

| OS | Emplacement |
|---|---|
| macOS | `~/Library/Application Support/fr.cio.servermanager/` |
| Windows | `%APPDATA%\fr.cio.servermanager\` |

Contenu :
- `config.json` : configuration (profils, services, paramètres).
- `backups/` : sauvegardes automatiques.
- `runtime.json` : PID lancés par l'application, pour la ré-adoption après un redémarrage.
- `events.jsonl` : historique.
- `logs/<service>/` : `stdout.log` et `stderr.log` capturés, avec rotation.

## Limites connues

- **4D Server** : sans URL d'arrêt, un serveur en mode `--headless` ne peut pas être quitté proprement depuis l'extérieur (limite documentée par 4D). Un serveur avec interface peut afficher un dialogue de confirmation si des clients sont connectés : l'arrêt attend alors le délai configuré. Sous Windows, une instance ouverte depuis l'Explorateur (sans ligne de commande) ne peut pas être identifiée avec certitude. Elle est affichée comme « non identifiée » et n'est jamais arrêtée.
- **Windows** : le code Windows est vérifié à la compilation (`cargo check --target x86_64-pc-windows-msvc`). Les tests d'intégration n'ont été exécutés que sous macOS ; sous Windows, la CI les lance sans bloquer le pipeline.
- **CPU** : pourcentage de la capacité totale de la machine (somme des processus du service divisée par le nombre de cœurs logiques).
- La détection d'une application Node externe est certaine lorsqu'un processus `node` du dossier du projet écoute sur le port configuré. Sinon, elle reste « probable ».
