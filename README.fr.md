# PrintSearch

[English](README.md) · **Français**

Une seule barre de recherche pour les modèles d'impression 3D de **Thingiverse**, **Printables**, **MakerWorld**, **Thangs**, **Cults** et **MyMiniFactory**.
Une petite application Rust avec une interface web locale et un mode ligne de commande : recherchez sur les six sites en même temps, filtrez et triez les résultats, likez un modèle ou ajoutez-le à une collection, et retrouvez vos recherches récentes. Ce code a été écrit par Claude afin de garantir une transparence totale ; je n'aurais jamais pu le faire tout seul : cela m'aurait pris trop de temps et je n'ai pas les connaissances nécessaires.

![Capture d'écran de PrintSearch 1](printsearch.png)

> **Non affilié à Thingiverse, Printables, MakerWorld, Thangs, Cults, MyMiniFactory ni Atomm.** Les noms et logos appartiennent à leurs propriétaires et ne servent qu'à identifier chaque source. Voir [Limites et mentions légales](#limites-et-mentions-légales).

<!-- Ajoutez une capture d'écran ici : ![PrintSearch](docs/screenshot.png) -->

## Fonctionnalités

- Recherche en parallèle sur **Thingiverse, Printables, MakerWorld, Thangs, Cults et MyMiniFactory** ; les résultats sont entrelacés par site et s'affichent dès que chaque site répond (un site lent ne retarde jamais les autres).
- Un **mode laser** (interrupteur à côté de la barre de recherche) : la même recherche unique, pour les **fichiers de découpe et de gravure laser** de la section *Laser & Cut Models* de MakerWorld, d'**Atomm** et de **Cults** (voir [Mode laser](#mode-laser)).
- Filtres : **sites, prix (gratuit / payant), tri (pertinence / likes / téléchargements), likes minimum, téléchargements minimum, résultats par site**. Changer un filtre relance la recherche automatiquement.
- **Charger plus de résultats** (pagination) et petit cache pour que les recherches répétées soient rapides.
- **Comptes pour plusieurs personnes** (utilisateurs simples ou administrateurs), chacun avec ses favoris, collections, historique, likes et connexions, et un **accès depuis votre réseau local** facultatif (voir [Premier démarrage, comptes et accès réseau](#premier-démarrage-comptes-et-accès-réseau)).
- **Favoris (★) et collections à vous**, enregistrés en local : mettez une étoile à un modèle ou rangez-le dans une ou plusieurs collections depuis sa carte, puis retrouvez tout dans **★ Ma bibliothèque** (voir [Favoris et collections](#favoris-et-collections)).
- **Like** et **ajout à une collection Thingiverse en ligne** depuis les cartes de résultats (voir [fonctionnalités par site](#fonctionnalités-par-site)).
- **Historique de recherche** sous la barre de recherche (désactivable) et **choix de la langue** (anglais par défaut ; français et allemand disponibles).
- Strictement local : le serveur n'écoute que sur `127.0.0.1` et refuse les requêtes qui ne viennent pas de `localhost:8787` (protection contre les pages web malveillantes) ; vos jetons ne quittent pas votre ordinateur.
- **Tourne en arrière-plan, sans fenêtre de terminal :** une **icône dans la barre d'état** (Windows) / zone de notification (Linux) ouvre l'interface, la console ou ferme l'application.
- Une **console** intégrée (⚙ Paramètres → Paramètres avancés) qui accepte les mêmes commandes que le terminal, et une **commande `logs`** pour afficher ou exporter le journal de l'application (rapports de bug).
- **Vérification des mises à jour** auprès de ce dépôt GitHub (Paramètres, ligne de commande, et une discrète notification au démarrage que vous pouvez désactiver). Rien n'est téléchargé ni installé automatiquement.
- Utilisable aussi en **ligne de commande**.

## Prérequis

| Quoi | Pourquoi |
|---|---|
| [Rust](https://rustup.rs) (stable) | pour compiler depuis les sources |
| Un **navigateur basé sur Chromium** : Chrome, **Edge**, Brave, Vivaldi ou Chromium | MakerWorld et Thangs n'ont pas d'API publique exploitable : ils sont lus avec un navigateur sans interface. Thingiverse s'en sert en repli quand vous n'avez pas de jeton. **Windows est livré avec Edge**, il n'y a donc en général rien à installer. Firefox et Safari ne sont pas pris en charge. Vous choisissez lequel dans ⚙ Paramètres. |
| `rustfmt` (inclus dans une installation `rustup` normale) | nécessaire pour compiler la dépendance `headless_chrome` ; si Rust a été installé avec le profil *minimal*, lancez `rustup component add rustfmt` |
| Windows uniquement : *Visual Studio Build Tools* (« Desktop development with C++ ») | requis par Rust sous Windows |

Pas besoin d'OpenSSL (le projet utilise `rustls`).

## Installation

### Depuis les sources (Linux, macOS, Windows)

```bash
git clone https://github.com/Print-lab/PrintSearch.git
cd PrintSearch
cargo build --release
```

Le binaire est `target/release/printsearch` (`target\release\printsearch.exe` sous Windows). L'interface web et les icônes y sont intégrées : un seul fichier.

### Docker / Docker Compose

Avec Docker Engine et le plugin Compose installés, lancez depuis la racine du dépôt :

```bash
docker compose up -d --build
```

Ouvrez <http://localhost:8787>. La configuration, les profils des comptes, les jetons et les journaux sont conservés dans le volume `printsearch-data`. L'image inclut Chromium pour MakerWorld, Thangs et le repli Thingiverse ; le conteneur doit pouvoir lancer Chromium pour rechercher sur ces sites. L'application tourne sans icône de barre d'état.

Compose publie le port 8787 sur toutes les interfaces réseau de l'hôte (`8787:8787`). Depuis un autre appareil du réseau local, ouvrez `http://IP_DU_SERVEUR:8787` ; autorisez le port 8787 dans le pare-feu si nécessaire. Les IP privées/du LAN sont acceptées par défaut ; ajoutez les noms DNS personnalisés via `PRINTSEARCH_ALLOWED_HOSTS` dans `.env` si besoin.

**Premier démarrage :** créez le premier administrateur depuis l'hôte Docker en ouvrant `http://localhost:8787` sur cette machine. L'administration est réservée aux connexions locales. Pour l'autoriser aussi depuis un appareil distant de confiance, ajoutez son IP fixe à `PRINTSEARCH_LOCAL_PEERS` dans `.env`, en conservant `172.30.0.1` (passerelle Docker), puis recréez le conteneur. Cela accorde des droits d'administration complets : ne faites confiance qu'à un appareil que vous contrôlez.

La connexion est en HTTP non chiffré : les mots de passe et jetons peuvent être observés sur le réseau. Utilisez uniquement un LAN de confiance ou un proxy HTTPS correctement configuré. N'exposez pas directement le service sur Internet. La console intégrée se trouve dans **Paramètres → Paramètres avancés → Ouvrir la console** ; elle est réservée aux connexions locales et aux adresses explicitement approuvées ci-dessus.

Compose réserve `256 Mo` de mémoire partagée à Chromium et limite par défaut à un le nombre d'onglets simultanés pour les NAS peu puissants (`PRINTSEARCH_BROWSER_MAX_TABS=1` ; valeur par défaut de l'application : trois). Les recherches navigateur peuvent prendre jusqu'à 150 secondes. Compose active `--no-sandbox` par défaut car certains noyaux CasaOS/Docker bloquent le sandbox ; l'application tourne tout de même comme utilisateur non privilégié. Cela réduit l'isolation du navigateur. Définissez `PRINTSEARCH_CHROMIUM_NO_SANDBOX=0` dans `.env` pour réactiver le sandbox si l'hôte le permet.

Les fonctions ajoutées en v0.6.0 sont incluses : thèmes et couleur mémorisés par navigateur, favoris/collections et import-export de paramètres, clé API et MCP. Comme l'application tourne dans un conteneur, la commande `printsearch mcp` en stdio n'est pas directement disponible pour un client sur l'hôte ; utilisez l'interface HTTP MCP à `http://localhost:8787/mcp` avec une clé API, ou installez le binaire natif pour le transport stdio.

Exemple : connecter un site depuis le CLI du conteneur (la configuration est conservée dans le volume) :

```bash
docker compose exec printsearch printsearch login printables --token <JETON>
```

Commandes d'administration utiles :

```bash
docker compose exec printsearch printsearch admin status
# Si le mot de passe administrateur est perdu, arrêtez d'abord le service :
docker compose stop printsearch
docker compose run --rm --no-deps --entrypoint /usr/local/bin/printsearch printsearch admin reset
docker compose up -d printsearch
```

Arrêtez avec `docker compose down` (volume et données conservés). Pour supprimer aussi les données : `docker compose down -v`.

### Paquet Debian / Ubuntu (`.deb`)

```bash
cargo install cargo-deb
cargo deb
sudo apt install ./target/debian/printsearch_*_amd64.deb
```

Le paquet *recommande* un navigateur basé sur Chromium (Chromium, Chrome, Edge ou Brave), donc `apt` proposera d'en installer un. Après l'installation, « PrintSearch » apparaît dans le menu des applications et la commande `printsearch` est disponible dans le terminal. Avant de distribuer le paquet, renseignez `maintainer` dans `Cargo.toml`.

### Exécutable Windows

L'`.exe` embarque l'icône de l'application. 
Compilez sous Windows avec `cargo build --release`, puis copiez `target\release\printsearch.exe` où vous voulez. Une fenêtre de console reste ouverte pendant l'utilisation : la fermer arrête le serveur. SmartScreen ou le pare-feu peuvent afficher une alerte au premier lancement (le serveur n'écoute qu'en local, vous pouvez autoriser).

### Compiler l'`.exe` Windows depuis Linux

```bash
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

L'icône est intégrée avec `windres` (fourni par `mingw-w64`) ; s'il manque, la compilation réussit quand même, simplement sans icône (un avertissement s'affiche).

### Paquets compilés sur GitHub (releases)

Le dépôt contient un workflow **GitHub Actions**, `.github/workflows/build.yml`, pour publier une version sans avoir trois ordinateurs. À chaque push sur `main` et à chaque pull request, il lance les tests sous Linux, macOS et Windows et construit les paquets ; on les télécharge depuis la page de l'exécution, onglet **Actions**. Quand vous poussez une étiquette, il crée aussi la **release GitHub** :

```bash
git tag v0.5.0 && git push origin v0.5.0     # l'étiquette doit correspondre à la version de Cargo.toml
```

| Fichier de la release | Pour |
|---|---|
| `printsearch_<version>-1_amd64.deb` | Debian, Ubuntu et dérivés (compilé sous Ubuntu 22.04 : s'installe aussi sous Debian 12 et plus récent) |
| `printsearch-<version>-linux-x86_64.tar.gz` | les autres distributions Linux (le binaire, le lanceur et l'icône) |
| `printsearch-<version>-windows-x86_64.zip` | Windows 10 et plus récent : `printsearch.exe` avec son icône |
| `printsearch-<version>-macos-universal.tar.gz` | macOS 11 et plus récent, Apple Silicon et Intel |
| `SHA256SUMS-*.txt` | sommes de contrôle |

Les notes de version sont tirées de la section de `CHANGELOG.md` et `CHANGELOG.fr.md` qui porte le numéro de la version : écrivez le changelog **avant** de poser l'étiquette.

GitHub retire de temps en temps ses images de machines (`macos-14` a disparu le 2 novembre 2026), et un job qui en demande une retirée échoue aussitôt avec *« The configuration … is not supported »*. Dans ce cas, changez la ligne `runs-on:` du job concerné pour l'étiquette actuelle. La prochaine à surveiller est `ubuntu-22.04`, utilisée pour le paquet Linux afin que le `.deb` s'installe aussi sur les systèmes plus anciens : elle est retirée en avril 2027. Ensuite, utilisez `ubuntu-24.04` (le `.deb` demandera alors Debian 13, Ubuntu 24.04 ou plus récent) ou compilez dans un conteneur `debian:12`.

### macOS

Il n'y a pas d'installateur : sous macOS, PrintSearch est un programme lancé depuis le terminal (pas d'icône de barre d'état), et il a besoin de Chrome, Chromium, Edge ou Brave pour les sites sans API. Sur un Mac, `cargo build --release` fonctionne comme sous Linux. Le binaire de la release est signé « ad hoc » (Apple Silicon refuse les programmes non signés) mais pas notarisé par Apple : macOS le bloque donc au premier lancement s'il a été téléchargé avec un navigateur. Clic droit → *Ouvrir*, ou `xattr -d com.apple.quarantine ./printsearch`.

## Mise à jour

**⚙ Paramètres → Mises à jour → Rechercher des mises à jour** (ou `printsearch update`) compare votre version à la dernière version publiée sur GitHub. Par défaut, l'application vérifie aussi une fois au démarrage et affiche une petite notification si une version plus récente existe ; décochez *Vérifier automatiquement au démarrage* pour le désactiver. **Rien n'est téléchargé ni installé à votre place** ; pour mettre à jour :

- **Depuis les sources :** `git pull`, puis `cargo build --release`.
- **Debian / Ubuntu :** téléchargez le nouveau `.deb` depuis la [page des Releases](https://github.com/Print-lab/PrintSearch/releases) et lancez `sudo apt install ./printsearch_*_amd64.deb`.
- **Windows :** remplacez `printsearch.exe` par le nouveau.

La vérification ne contacte que GitHub (`api.github.com`, ou `github.com` si la limite de requêtes de l'API est atteinte) et n'envoie rien d'autre qu'une requête standard.

## Utilisation

### Interface web

![Capture d'écran de PrintSearch 2](printsearch-2.png)

Lancez **PrintSearch** depuis le menu des applications (ou `printsearch` sans argument). Il démarre en arrière-plan **sans aucune fenêtre de terminal**, affiche son **icône dans la barre d'état** et ouvre votre navigateur sur **http://localhost:8787**. Le relancer ouvre simplement l'instance déjà en cours. Lancé depuis un terminal, il **se détache tout seul** et vous rend l'invite, donc aucune fenêtre de terminal n'a besoin de rester ouverte (Linux).

```bash
printsearch                 # application en arrière-plan + icône + ouvre le navigateur
printsearch serve           # idem, sans ouvrir le navigateur (ajoutez --open pour l'ouvrir)
printsearch serve --foreground # reste attaché à ce terminal, Ctrl+C pour arrêter
printsearch serve --no-tray # sans icône : tourne dans ce terminal, Ctrl+C pour arrêter
```

Tapez une recherche et validez avec Entrée. Les filtres sont sous la barre de recherche ; le bouton ⚙ (en haut à droite) ouvre la page **Paramètres**.

### Mode laser

L'interrupteur **Impression 3D / Laser** au-dessus de la barre de recherche change ce qui est recherché (votre choix est mémorisé par le navigateur). En mode laser, PrintSearch cherche des fichiers à découper ou à graver (SVG, DXF…), et non des modèles 3D, sur :

| Site | Ce qui est recherché | Comment |
|---|---|---|
| **MakerWorld Laser** | uniquement la section *Laser & Cut Models* (`makerworld.com/en/search/laser-and-cut-models`) | navigateur d'arrière-plan, sans compte |
| **Atomm** | les projets et modèles personnalisables d'[atomm.com](https://www.atomm.com/) (la communauté d'xTool) | navigateur d'arrière-plan, sans compte |
| **Cults Laser** | les créations de Cults trouvées avec vos mots plus « laser cut » | API officielle, la **même clé d'API gratuite** qu'en mode impression 3D |

Like et collections en ligne ne sont pas disponibles en mode laser, mais **les favoris ★ et vos collections locales fonctionnent** comme d'habitude. La ligne de commande a le même mode : `printsearch search "dessous de verre" --laser`.

À savoir : l'API de Cults n'a pas de filtre « laser » documenté, les mots *laser cut* sont donc ajoutés à votre recherche ; c'est un filtre par mots-clés et quelques modèles 3D peuvent s'y glisser. Si Atomm ne renvoie jamais rien, voir [Dépannage](#dépannage).

### Icône de la barre d'état

**Clic gauche** : ouvre l'interface ; **clic droit** : menu *Ouvrir PrintSearch*, *Quitter*. On peut aussi quitter depuis ⚙ Paramètres → Application, avec la commande `quit`, ou avec `printsearch quit` dans un terminal.

- **Windows :** l'icône peut être rangée dans la zone de débordement (la flèche `^` près de l'horloge) ; glissez-la sur la barre des tâches pour la garder visible.
- **Linux :** l'icône utilise le protocole StatusNotifierItem, affiché par KDE, XFCE, Cinnamon, MATE… Sous **GNOME**, installez l'extension *AppIndicator and KStatusNotifierItem Support*. Sans zone de notification, PrintSearch fonctionne quand même en arrière-plan : utilisez l'interface web, ou `printsearch quit` pour l'arrêter.
- **macOS :** pas d'icône dans cette version ; PrintSearch tourne dans le terminal (comme avec `serve --no-tray`).
- La langue du menu suit celle de l'interface, appliquée au prochain démarrage.
- Pour compiler sans icône (programme de terminal uniquement) : `cargo build --release --no-default-features`.

### Premier démarrage, comptes et accès réseau

La première fois que PrintSearch s'ouvre, un court **guide** (français, anglais ou allemand) vous accueille, vous demande de créer le premier compte — l'**administrateur** (un nom d'utilisateur et un mot de passe d'au moins 8 caractères) — et montre où se trouvent les choses. Vous pouvez passer le guide, ou seulement le compte (tout reste alors ouvert sur votre ordinateur, comme avant), et rejouer le guide depuis les paramètres.

**Comptes.** Un administrateur ajoute des comptes dans *Paramètres → Comptes* : des **utilisateurs simples** et d'autres **administrateurs**. Chaque compte a ses **propres** favoris et collections, historique de recherche, likes et connexions aux sites (son propre jeton Thingiverse, etc.) : les comptes ne voient jamais les données des autres. Le premier compte reprend ce que vous aviez avant les comptes (bibliothèque, historique, likes, connexions). La recherche sans compte n'est possible que sur l'ordinateur lui-même (et, si vous l'autorisez, depuis le réseau : voir plus bas).

| | Invité (non connecté) | Utilisateur | Administrateur |
|---|---|---|---|
| Recherche | sur l'ordinateur ; depuis le réseau seulement si autorisé | oui | oui |
| Favoris, collections, historique, likes, connexions personnelles, mot de passe et export | non | oui | oui |
| Comptes, accès réseau, navigateur de recherche, console, journaux, réglages de l'application | non | non | oui, **uniquement sur l'ordinateur qui exécute PrintSearch** |

On ne peut pas supprimer ni rétrograder le dernier administrateur, ni supprimer le compte qu'on utilise. La suppression d'un compte peut aussi effacer ses données (si vous les gardez, un nouveau compte du même nom les retrouve). Un administrateur peut réinitialiser le mot de passe d'un autre compte (la personne se reconnecte) ; personne ne peut lire un mot de passe.

**Accès réseau** (*Paramètres → Accès réseau*, administrateurs, sur l'ordinateur lui-même). Désactivé par défaut : seul cet ordinateur peut ouvrir PrintSearch. Activez-le pour laisser les autres ordinateurs de votre réseau local (téléphone, portable…) l'utiliser **avec leur propre compte** ; le changement s'applique tout de suite, sans redémarrage. La page affiche l'adresse à saisir sur les autres ordinateurs (par exemple `http://192.168.1.20:8787`). Outre les adresses IP des réseaux privés, les noms « .local » et les noms simples, vous pouvez ajouter d'autres noms (par exemple une adresse Tailscale). Vous pouvez aussi laisser le réseau **chercher sans compte** (rien d'autre).

- **La connexion est en HTTP simple, sans chiffrement.** Mots de passe et jetons circulent en clair sur votre réseau : à utiliser chez vous ou sur un autre réseau de confiance, jamais sur un Wi-Fi public. Pour plus large, placez PrintSearch derrière un proxy inverse qui fournit le HTTPS.
- **L'administration ne passe jamais par le réseau** : comptes, réglage réseau, navigateur de recherche, console, journaux et connexion OAuth sont refusés aux autres ordinateurs, même aux administrateurs. Utilisez l'ordinateur qui exécute PrintSearch (attention : l'ouvrir avec sa propre adresse réseau compte comme « un autre ordinateur » ; utilisez `localhost`).
- Seules les requêtes adressées à vos propres noms sont acceptées, ce qui empêche des pages web d'autres sites d'atteindre PrintSearch via votre navigateur (« DNS rebinding ») ; les noms publics doivent être ajoutés explicitement.
- **Ce que le mot de passe protège :** les autres personnes du même ordinateur ou du même réseau. Il ne remplace pas la protection de vos fichiers par le système : qui peut lire `config.json` et le dossier `users` peut lire les jetons qu'ils contiennent.
- **Comment c'est conservé :** les mots de passe ne sont enregistrés que sous forme d'empreintes Argon2id ; une connexion donne une session aléatoire gardée en mémoire (2 heures sans activité, 12 heures au plus, fermée à la déconnexion, à la suppression du compte, à la réinitialisation de son mot de passe ou au redémarrage). Après 5 mots de passe erronés pour un compte (15 depuis une même adresse), la connexion fait une pause de 30 secondes, puis plus longue (jusqu'à 15 minutes) : quelqu'un qui devine sans arrêt un nom peut donc bloquer brièvement ce compte.
- **Mot de passe administrateur perdu :** il ne peut pas être récupéré. Arrêtez PrintSearch (`printsearch quit`) et lancez `printsearch admin reset` : cela supprime les comptes administrateurs (les comptes simples et les données de chacun sont conservés) et désactive l'accès réseau ; créez ensuite un nouvel administrateur dans les paramètres. `printsearch admin status` liste les comptes.
- `PRINTSEARCH_BIND` (une adresse) l'emporte toujours sur le réglage réseau, pour qui exécute PrintSearch sur un serveur.

### Exporter et importer les paramètres

*Paramètres → Exporter les paramètres* enregistre un fichier JSON avec **vos** sites connectés, le nom et le rôle de votre compte, et les préférences gardées par votre navigateur (langue, historique activé ou non, vérification automatique des mises à jour) ; pour un administrateur, il contient aussi les réglages de l'application (navigateur de recherche, accès réseau, liste des comptes avec leurs rôles). Deux options : **inclure les jetons de connexion** (secret : le fichier permet à quiconque d'utiliser vos comptes ; il demande donc votre mot de passe, vous avertit et, sous Linux et macOS, n'est lisible que par vous quand il est écrit depuis le terminal) et **inclure mes favoris et mes collections**. Aucun mot de passe ni empreinte de mot de passe, ni l'historique de recherche, n'est jamais exporté. Depuis un terminal : `printsearch settings export [chemin] [--secrets] [--library] [--user NOM]`.

*Paramètres → Importer des paramètres* restaure un tel fichier, par exemple sur un nouvel ordinateur. PrintSearch vérifie d'abord le fichier et montre ce qu'il changerait, puis n'importe qu'après votre confirmation. Les **jetons de connexion** (si le fichier en contient) remplacent ceux des mêmes sites ; les **favoris et collections** (si le fichier en contient) sont *ajoutés* aux vôtres, jamais à leur place : ce que vous avez déjà garde sa position, et une collection de même nom est complétée au lieu d'être dupliquée ; les **réglages de l'interface** (langue, historique, vérification des mises à jour) sont appliqués à ce navigateur. Vous pouvez décocher les jetons ou la bibliothèque avant de choisir le fichier. Le fichier est traité comme non fiable : chaque jeton est vérifié comme s'il était saisi dans les paramètres, chaque modèle comme s'il venait d'une recherche, et une entrée inutilisable est ignorée et comptée. L'accès réseau, les comptes et le navigateur de recherche ne sont **jamais** importés, même par un administrateur (ouvrir PrintSearch au réseau doit rester un acte délibéré, et le navigateur de recherche désigne un programme à lancer) : l'import le signale et vous les modifiez dans les paramètres. Depuis un terminal : `printsearch settings import <fichier> [--dry-run] [--no-tokens] [--no-library] [--user NOM]`.

### Favoris et collections

Chaque carte de résultat a une **étoile ☆** (un clic garde le modèle dans vos favoris, un second le retire) et un bouton **📁 Mes collections** qui ouvre une petite fenêtre pour cocher les collections du modèle ou en créer une nouvelle au passage. Le **bouton ★ en haut à droite** (à côté de ⚙) ouvre **Ma bibliothèque** : un onglet pour les favoris et un par collection, un champ de filtre, et renommer / supprimer pour les collections. *Exporter (JSON)* enregistre une copie de l'ensemble.

- C'est **local** : tout est dans `library.json`, dans le dossier de données de l'application (`~/.local/share/printsearch/` sous Linux, `%LOCALAPPDATA%\printsearch\printsearch\data\` sous Windows), pas sur les sites ; cela fonctionne donc pour les six sites, sans compte. Ce n'est pas la même chose que *Like* ni que les collections Thingiverse en ligne.
- Chaque modèle enregistré garde le titre, l'image, le prix et les compteurs vus au moment de l'enregistrement ; ils ne sont pas actualisés ensuite. *Ouvrir ↗* mène au site pour l'état actuel.
- Quand le serveur écoute sur le réseau (`PRINTSEARCH_BIND`), la bibliothèque reste réservée à l'ordinateur qui exécute PrintSearch.
- Depuis un terminal ou la console : `printsearch favorites`, `printsearch collections`, `printsearch collections show <nom>` (et `new`, `rename`, `delete`, `remove`, `export`). L'ajout de modèles se fait depuis l'interface web.

### Console et commandes

**⚙ Paramètres → Paramètres avancés → Ouvrir la console** ouvre dans l'application une page de type terminal. Elle exécute **les mêmes commandes que le terminal** : tapez `help` pour les lister. `↑`/`↓` parcourent l'historique, `Tab` complète, `clear` efface l'écran, `lang en|fr` change la langue. Une commande contenant un jeton n'est jamais gardée dans l'historique et est masquée à l'écran et dans le journal.

### Ligne de commande

```bash
printsearch search "benchy"
printsearch search "support casque" --sites thingiverse,printables -l 5
printsearch search "vase" --price free --sort likes --min-likes 100 --page 2
printsearch search "dessous de verre" --laser      # mode laser : MakerWorld Laser & Cut, Atomm, Cults

printsearch login thingiverse                      # OAuth (voir plus bas)
printsearch login printables --token <JETON>
printsearch like thingiverse 763622
printsearch collect thingiverse <ID_COLLECTION> 763622

printsearch favorites                              # vos favoris locaux (★)
printsearch settings export --library              # exporter les paramètres (--secrets pour les jetons)
printsearch settings import reglages.json --dry-run  # voir ce qu'un fichier exporté changerait
printsearch admin status                           # les comptes et le réglage réseau
printsearch favorites --user ann                   # les favoris d'un compte (obligatoire avec plusieurs comptes)
printsearch collections show "Vases"               # modèles d'une de vos collections locales
printsearch update                                 # vérifie sur GitHub s'il existe une version plus récente
printsearch status                                 # version, navigateur, connexions, emplacement du journal
printsearch logs                                   # 50 dernières lignes du journal (-n 200, --level warn)
printsearch logs export                            # journal complet + en-tête de diagnostic -> dossier Téléchargements
printsearch quit                                   # ferme le PrintSearch en cours
printsearch --version
```

Tout cela fonctionne aussi dans la console de l'application. Sous **Windows**, le programme n'a pas de fenêtre de console propre : lancé depuis un terminal, il s'y rattache et affiche son résultat, mais l'invite peut revenir avant la sortie (utilisez `printsearch.exe ... | more`, ou PowerShell, pour attendre).

`-l/--limit` est le nombre de résultats *par site* et *par page* ; `--page` commence à 1.

### Choisir le navigateur utilisé pour les recherches

⚙ **Paramètres → Navigateur utilisé pour les recherches** : *Automatique* (le premier trouvé, dans l'ordre Chrome, Edge, Brave, Vivaldi, Chromium), un navigateur détecté, ou un **chemin personnalisé** vers n'importe quel exécutable basé sur Chromium. En ligne de commande :

```bash
printsearch browser                 # liste les navigateurs détectés et le choix actuel
printsearch browser edge            # chrome | edge | brave | vivaldi | chromium | auto | /chemin/du/navigateur
```

Le navigateur tourne en arrière-plan (sans fenêtre), images désactivées pour aller plus vite ; votre navigation personnelle n'est pas touchée.

## Connecter vos comptes

**La recherche fonctionne sans compte** sur Printables et MakerWorld. La connexion n'est utile que pour les actions sur votre compte (like, collections) et, sur Thingiverse, pour une recherche plus rapide et plus complète.

Tout se passe dans **⚙ Paramètres → Connexion aux sites** : chaque site a un badge d'état et un champ pour coller un jeton. Cliquez sur **Enregistrer le jeton** ; **Se déconnecter** le supprime.

### Thingiverse

Sans jeton, la recherche lit le site avec un navigateur en arrière-plan (plus lent ; sans auteur, likes ni téléchargements). Avec un jeton, elle utilise l'API officielle : rapide, avec auteur, likes et téléchargements. Un jeton est **obligatoire pour Like et les collections**.

**Option A, App Token (la plus simple).**
1. Connectez-vous sur <https://www.thingiverse.com/developers> et créez une app.
2. Copiez son **App Token**.
3. Collez-le dans Paramètres → Thingiverse → *Enregistrer le jeton*.

**Option B, connexion OAuth.**
1. Créez une app sur <https://www.thingiverse.com/developers> et définissez l'URI de redirection `http://localhost:8787/callback`.
2. Définissez vos identifiants **avant** de lancer l'application :

   ```bash
   # Linux / macOS
   export THINGIVERSE_CLIENT_ID="..."
   export THINGIVERSE_CLIENT_SECRET="..."
   printsearch serve
   ```
   ```powershell
   # Windows PowerShell
   $env:THINGIVERSE_CLIENT_ID="..."; $env:THINGIVERSE_CLIENT_SECRET="..."
   .\printsearch.exe serve
   ```
3. Dans les Paramètres, un bouton **Se connecter avec Thingiverse** apparaît. Après autorisation, vous revenez sur la page Paramètres.

Le bouton OAuth n'apparaît pas quand l'application est lancée depuis un menu ou par double-clic (pas de variables d'environnement) : utilisez alors l'option A. L'équivalent en ligne de commande est `printsearch login thingiverse`.

Vous pouvez aussi définir la variable d'environnement `THINGIVERSE_APP_TOKEN` au lieu d'enregistrer un jeton.

### Printables

La recherche fonctionne sans connexion. Pour utiliser **Like**, collez un jeton Bearer de votre session de navigateur :

1. Connectez-vous sur <https://www.printables.com>.
2. Ouvrez les outils de développement (<kbd>F12</kbd>) → onglet **Réseau**, puis rechargez la page.
3. Cliquez sur une requête vers `api.printables.com` ; dans **En-têtes de requête**, copiez la valeur après `Authorization: Bearer `.
4. Collez-la dans Paramètres → Printables → *Enregistrer le jeton*.

Ces jetons **expirent** : si Like se met à échouer, recommencez. Traitez un jeton comme un mot de passe.

### MakerWorld

La recherche fonctionne sans connexion (navigateur basé sur Chromium requis). Like et collections ne sont **pas encore implémentés** pour MakerWorld ; le champ existe dans les Paramètres pour plus tard et n'a pour l'instant aucun effet.

### Cults

Cults est protégé par un contrôle anti-robot (Cloudflare) qui bloque la navigation automatisée : PrintSearch utilise donc son **API officielle**, qui demande une clé gratuite. Dans votre compte Cults, créez une clé d'API (<https://cults3d.com/en/api/keys>), puis saisissez votre **nom d'utilisateur** Cults et la **clé** dans **⚙ Paramètres → Cults**. En ligne de commande : `printsearch login cults3d --token <nom_utilisateur>:<cle_api>`. Recherche seulement (pas de Like ni de collections). Tant qu'aucune clé n'est enregistrée, Cults est ignoré et un message au-dessus des résultats l'explique.

### MyMiniFactory

MyMiniFactory bloque la navigation automatisée et demande aux applications d'utiliser son **API officielle**, qui demande une clé d'API gratuite : créez une application dans votre compte MyMiniFactory (<https://www.myminifactory.com/pages/for-developers>) et collez sa clé dans **⚙ Paramètres → MyMiniFactory** (ou `printsearch login myminifactory --token <cle_api>`). Recherche seulement. **Cette intégration n'a pas pu être testée avec une vraie clé quand elle a été écrite** : en cas d'erreur, le message affiché est la réponse de l'API ; signalez-le dans une issue pour qu'il soit corrigé.

### Où sont stockés les jetons

Dans un fichier `config.json` du dossier de configuration de l'application (typiquement `~/.config/printsearch/` sous Linux, `%APPDATA%\printsearch\printsearch\config\` sous Windows, `~/Library/Application Support/` sous macOS), avec des droits réservés au propriétaire sous Unix. La désinstallation ne le supprime pas. La **langue et l'historique de recherche** sont enregistrés à part, dans votre navigateur (`localStorage` de `localhost:8787`).

## Utilisation sur un serveur sans écran (Linux)

PrintSearch peut tourner sur une machine Linux sans écran (serveur domestique, Raspberry Pi…) et être utilisé depuis les autres ordinateurs de votre réseau.

1. Installez le `.deb` (ou copiez le binaire) et un navigateur basé sur Chromium (`sudo apt install chromium`) : MakerWorld, Thangs et Thingiverse sans jeton en ont besoin.
2. Lancez-le sans icône : `printsearch serve --no-tray`.
3. Pour y accéder depuis d'autres ordinateurs, indiquez où il écoute et quels noms d'hôte les clients utilisent :

   ```bash
   PRINTSEARCH_BIND=0.0.0.0 PRINTSEARCH_ALLOWED_HOSTS=printsearch.lan,192.168.1.20 printsearch serve --no-tray
   ```

   Ouvrez ensuite `http://printsearch.lan:8787` (ou l'adresse IP) depuis un autre ordinateur. `PRINTSEARCH_BIND` est une adresse IP (par défaut `127.0.0.1` : cet ordinateur seulement ; le port est toujours 8787). `PRINTSEARCH_ALLOWED_HOSTS` liste, séparés par des virgules, les noms d'hôte et adresses saisis dans les navigateurs des clients ; toute requête avec un autre `Host` ou `Origin` est refusée.

**Ce que les autres ordinateurs peuvent faire.** Il n'y a pas d'authentification : quand le serveur écoute au-delà de son propre ordinateur, **les clients des autres ordinateurs ne peuvent que rechercher**. Tout ce qui agit sur vos comptes ou administre l'application reste réservé à l'ordinateur qui fait tourner PrintSearch : enregistrer des jetons, Like et collections, le choix du navigateur, la console, les journaux et *Quitter*. Faites cette partie sur le serveur lui-même (`printsearch login …`, `printsearch browser …`) ou par un tunnel SSH (`ssh -L 8787:localhost:8787 serveur`, puis ouvrez `http://localhost:8787` : par le tunnel vous comptez comme local et avez tout). Ne placez **pas** devant PrintSearch un reverse proxy tournant sur la même machine sans authentification : ses requêtes sembleraient locales. N'exposez-le que sur un réseau de confiance, et ne redirigez jamais le port 8787 vers Internet. La connexion OAuth de Thingiverse ne fonctionne que sur le serveur lui-même (son adresse de retour est `localhost`) : utilisez-y un App Token.

Un service systemd minimal (`/etc/systemd/system/printsearch.service`) :

```ini
[Unit]
Description=PrintSearch
After=network-online.target

[Service]
User=printsearch
ExecStart=/usr/bin/printsearch serve --no-tray
Environment=PRINTSEARCH_BIND=0.0.0.0
Environment=PRINTSEARCH_ALLOWED_HOSTS=printsearch.lan,192.168.1.20
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

Créez d'abord l'utilisateur (`sudo useradd -m printsearch`), puis `sudo systemctl enable --now printsearch`. Le journal est dans `~/.local/share/printsearch/logs/` de cet utilisateur (`sudo -u printsearch printsearch logs`).

## Journaux et rapports de bug

PrintSearch tient un journal de ce qu'il fait (recherches, erreurs, démarrage du navigateur, mises à jour). Il **ne contient jamais vos jetons**, mais il contient vos termes de recherche et reste sur votre ordinateur. Emplacement : `~/.local/share/printsearch/logs/` sous Linux, `%LOCALAPPDATA%\printsearch\printsearch\data\logs\` sous Windows (`printsearch logs path` l'affiche). Il est limité à environ 2 Mo (une rotation).

```bash
printsearch logs                  # 50 dernières lignes
printsearch logs -n 200 --level warn
printsearch logs export           # fichier dans le dossier Téléchargements, avec un en-tête de diagnostic
printsearch logs export C:\temp\log.txt
printsearch logs clear
```

Dans l'application, ⚙ Paramètres → Paramètres avancés → **Télécharger les journaux** (ou le bouton de la console) enregistre le même fichier. Joignez-le à votre rapport de bug (relisez-le d'abord : il contient vos recherches).

## Fonctionnalités par site

| | Thingiverse | Printables | MakerWorld | Thangs | Cults | MyMiniFactory |
|---|---|---|---|---|---|---|
| Recherche sans connexion | ✅ via un navigateur (plus lent, données limitées) | ✅ | ✅ via un navigateur (données limitées) | ✅ via un navigateur (données limitées) | ❌ clé d'API gratuite nécessaire | ❌ clé d'API gratuite nécessaire |
| Recherche avec jeton | ✅ API officielle (rapide, données complètes) | n/a | n/a | n/a | ✅ API officielle (nom d'utilisateur + clé d'API) | ⚠️ API officielle (clé d'API), non testée |
| Auteur / likes / téléchargements | ✅ avec jeton | ✅ | ❌ | ❌ | ✅ | ⚠️ au mieux |
| Filtre de prix | ✅ toujours gratuit | ⚠️ au mieux | ❌ inconnu | ❌ inconnu | ✅ | ❌ inconnu |
| Like | ⚠️ avec jeton, expérimental | ⚠️ avec jeton, expérimental | ❌ | ❌ | ❌ | ❌ |
| Ajout à une collection | ⚠️ avec jeton, expérimental | ❌ | ❌ | ❌ | ❌ | ❌ |

**Thangs** se recherche sans compte : PrintSearch lit sa page de résultats avec le navigateur d'arrière-plan et affiche le titre, l'image et le lien de chaque modèle ; ses cartes n'ont que le lien *Ouvrir*. **Cults** et **MyMiniFactory** bloquent la navigation automatisée et demandent aux applications d'utiliser leurs API officielles : ils ne sont donc recherchés **qu'une fois une clé d'API gratuite ajoutée** dans les Paramètres (voir *Connecter vos comptes*) ; d'ici là ils sont ignorés et un message l'explique. Like et les collections ne sont pas disponibles pour ces trois sites.

⚠️ *Expérimental* : les points d'accès de Printables et MakerWorld sont **non officiels**, et les routes like/collection de Thingiverse ont été écrites d'après la description de l'API publique sans être vérifiées avec un vrai compte. Elles peuvent demander des ajustements. Les pull requests sont les bienvenues.

Quand une valeur est inconnue (par exemple les likes sur MakerWorld), les filtres « likes min / téléchargements min » n'excluent pas le modèle, et un prix inconnu est traité comme gratuit par le filtre *Gratuit*.

## Dépannage

- **« Aucun navigateur basé sur Chromium trouvé »** : installez Chrome, Edge, Brave ou Chromium, ou choisissez-en un (ou saisissez son chemin) dans ⚙ Paramètres → *Navigateur utilisé pour les recherches*. `printsearch browser` liste ce qui a été détecté.
- **« Le navigateur ne démarre pas (délai de 35 s) »** : le navigateur choisi n'est probablement pas basé sur Chromium (ou le chemin est faux). Choisissez-en un autre dans les Paramètres.
- **MakerWorld ou Thingiverse ne renvoie rien / « aucun résultat lu »** : le site affiche probablement une vérification anti-bot (par exemple une page intitulée « Just a moment… ») que le navigateur automatisé ne passe pas toujours. Pour Thingiverse, connectez-vous avec un App Token pour passer par l'API. Le bandeau d'erreur affiche le titre de la page lue, ce qui aide au diagnostic.
- **Atomm ne renvoie rien (mode laser)** : l'erreur indique le titre de la page, le début de son texte et les derniers liens de la page. PrintSearch lit `https://www.atomm.com/search-result?q=<mots>&type=all` ; si Atomm change cette page, ouvrez atomm.com, faites une recherche, copiez l'adresse de la page de résultats et donnez-la à PrintSearch avec la variable d'environnement `PRINTSEARCH_ATOMM_SEARCH_URL`, avec `{q}` à l'endroit des mots recherchés, par exemple `PRINTSEARCH_ATOMM_SEARCH_URL='https://www.atomm.com/search-result?q={q}&type=all'`.
- **Thingiverse est lent sans jeton** : c'est le repli par navigateur ; utilisez un App Token.
- **Printables renvoie une erreur GraphQL ou rien** : l'API non officielle a peut-être changé ; ouvrez une issue avec le message.
- **Like échoue** : votre jeton a peut-être expiré ou la route a changé (voir *Fonctionnalités par site*).
- **Rien de visible au lancement** : PrintSearch tourne en arrière-plan ; cherchez l'icône dans la barre d'état, ou ouvrez <http://localhost:8787>. Si le port est déjà pris par un autre programme, `printsearch logs` l'explique.
- **Cults / MyMiniFactory ne sont pas recherchés** : ils demandent une clé d'API gratuite (⚙ Paramètres). Un message au-dessus des résultats l'indique. Si Cults répond *refused the credentials*, vérifiez votre nom d'utilisateur et votre clé d'API (la clé n'est pas votre mot de passe).
- **Pas d'icône sous GNOME** : installez l'extension *AppIndicator* (voir *Icône de la barre d'état*). En attendant, utilisez l'interface web et `printsearch quit`.
- **Port 8787 utilisé** par un autre programme : le port est fixe (la redirection OAuth de Thingiverse en dépend). Fermez ce programme. (Lancer PrintSearch deux fois ne pose pas de problème : le second lancement ouvre simplement le premier.)
- **« limite de requêtes GitHub atteinte »** (vérification des mises à jour) : GitHub limite les appels anonymes à son API par adresse IP. L'application se rabat alors sur la page publique des releases ; si les deux échouent, réessayez plus tard.
- **« invalid peer certificate » / erreurs TLS** derrière un proxy d'entreprise ou un antivirus qui inspecte le HTTPS : l'application utilise le magasin de certificats du système, installez-y le certificat racine de votre organisation.
- Les **messages d'erreur** venant du serveur (bandeau rouge) sont en anglais ; l'interface, elle, est traduite en anglais, français et allemand.

## Limites et mentions légales

- MakerWorld, Thangs et Printables sont consultés par des moyens **non officiels** (un navigateur sans interface qui lit leurs pages, et un point d'accès GraphQL non documenté pour Printables). Cults et MyMiniFactory sont consultés par leurs **API officielles**, avec votre propre clé. L'adresse de recherche et la forme des liens de Thangs, ainsi que les champs de l'API MyMiniFactory, n'ont pas pu être vérifiés avec une vraie session au moment de leur ajout. Ceux-ci peuvent changer ou être bloqués à tout moment, et leurs conditions d'utilisation peuvent restreindre l'accès automatisé. Utilisez PrintSearch pour un **usage personnel, avec un volume de requêtes raisonnable**, et consultez les conditions de chaque site. Vous êtes responsable de votre usage.
- Le mode laser lit MakerWorld et Atomm avec le navigateur d'arrière-plan (moyens non officiels, comme les autres sites lus par navigateur) et Cults par son API officielle. Le filtre laser de Cults est une recherche par mots-clés (voir [Mode laser](#mode-laser)).
- Aucune affiliation ni approbation de la part de Thingiverse (MakerBot/UltiMaker), Printables (Prusa Research), MakerWorld (Bambu Lab) ou Atomm (xTool). Les marques et logos appartiennent à leurs propriétaires.
- Les résultats, miniatures et modèles appartiennent à leurs auteurs ; respectez toujours la licence de chaque modèle.

## Structure du projet

```
src/main.rs            CLI (clap) et point d'entrée
.github/workflows/     GitHub Actions : tests, paquets (Linux, Windows, macOS), releases
src/app.rs             cycle de vie : instance unique, thread du serveur, icône, arrêt propre
src/tray.rs            icône de la barre d'état / zone de notification (Windows, Linux)
src/commands.rs        commandes partagées par le terminal et la console intégrée
src/log.rs             fichier de journal, rotation, export
src/server.rs          serveur web local (axum) + API JSON
src/search.rs          recherche multi-sites, fusion, filtres, tri
src/browser.rs         lecteur de pages sans interface (détection, instance partagée, cache)
src/providers/         un fichier par site (Thingiverse, Printables, MakerWorld, Atomm, Cults, MyMiniFactory) + web.rs (Thangs) ; MakerWorld et Cults servent aussi le mode laser
src/config.rs          stockage des jetons
src/library.rs         favoris et collections locaux (library.json)
src/admin.rs           comptes, mots de passe, sessions, frein de connexion
src/access.rs          qui peut faire quoi (invité, utilisateur, administrateur ; ici ou sur le réseau)
src/profile.rs         les données propres à chaque personne (historique, likes, connexions)
src/export.rs          export des paramètres
web/index.html         tout le front-end (intégré au binaire)
web/icons/             icônes des sites (à remplacer puis recompiler)
packaging/             lanceur .desktop et icône pour le .deb
```

Ajouter un site, c'est ajouter dans `src/providers/` un fichier qui implémente le trait `Provider`.

## Historique des versions

Voir [CHANGELOG.fr.md](CHANGELOG.fr.md).

**Remerciements :** la traduction allemande, l'idée des réglages `PRINTSEARCH_BIND` / `PRINTSEARCH_ALLOWED_HOSTS`, la documentation du serveur sans écran et les commentaires et messages en anglais viennent d'une contribution de [@Leviathan09](https://github.com/Leviathan09) ([#1](https://github.com/Print-lab/PrintSearch/issues/1), [#2](https://github.com/Print-lab/PrintSearch/pull/2)), adaptée à cette version.

## Contribuer

Les [issues](https://github.com/Print-lab/PrintSearch/issues) et pull requests sont bienvenues, en particulier pour vérifier ou corriger les points d'accès expérimentaux, ajouter des sites et des traductions (l'objet `I18N` dans `web/index.html`).

## Clé API et MCP

Créez une clé dans *Paramètres → Clé API et MCP* (sur l’ordinateur qui exécute PrintSearch). Elle n’ouvre que la recherche et vos favoris.

- HTTP : `GET /api/search?q=benchy` avec l’en-tête `Authorization: Bearer <clé>`.
- MCP en HTTP : `http://localhost:8787/mcp`, même en-tête.
- MCP en stdio : lancez `printsearch mcp` avec `PRINTSEARCH_API_KEY` défini (PrintSearch doit être lancé).

## Licence

PrintSearch est un logiciel libre, publié sous licence **GNU General Public License v3.0** (GPL-3.0). Voir le fichier [LICENSE](LICENSE).
