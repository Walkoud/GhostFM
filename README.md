<p align="center">
  <img src="assets/logo.png" width="230" alt="GhostFM logo">
</p>

<h1 align="center">GhostFM</h1>

<p align="center">
  <em>Silence during the round. Tunes back when you're dead.<br>It doesn't judge your aim.</em>
</p>

<p align="center">
  <img alt="Windows" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0ea5e9?style=for-the-badge">
  <img alt="Rust" src="https://img.shields.io/badge/built%20with-Rust-a855f7?style=for-the-badge">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-22d3ee?style=for-the-badge">
</p>

GhostFM est un petit outil Windows avec interface graphique : il **met en pause la musique en cours** (Spotify, YouTube dans Chrome, Edge, Firefox, Apple Music, etc.) quand un round commence dans **Valorant** ou **Counter-Strike 2**, et **relance exactement ce qu'il a mis en pause quand tu meurs**.

Aucune lecture de logs de jeu, aucune injection, aucun accès mémoire, aucun compte requis.

![Écran principal de GhostFM](docs/screenshot.png)

---

## Ce que fait l'outil

| Situation | Musique |
| --- | --- |
| Valorant : buy phase | Elle joue |
| Valorant : il reste 3 s de buy phase | **Pause** (juste avant le début du round) |
| Valorant : round en cours, tu es vivant | Reste en pause |
| Valorant : tu meurs (ou fin du round / retour menu / fermeture du jeu) | **Reprise** |
| Valorant : Deathmatch, Team Deathmatch, menu, agent select | Non touchée |
| CS2 : freeze time, warmup, menu | Elle joue |
| CS2 : passage en phase `live` | **Pause** |
| CS2 : tu meurs (santé 0 ou spectateur d'un autre joueur) | **Reprise** |
| CS2 : fin du round en étant vivant, retour menu, ou plus de données GSI depuis 15 s | **Reprise** |

Règles importantes :

- Si une musique joue au début du round, elle est mise en pause et c'est **exactement cette session** qui est relancée à la mort.
- Si **aucune musique ne joue** au début du round mais qu'une session musique est déjà en pause (BitChord, Spotify, etc.), GhostFM la garde en secours et la **relance à la mort** (une seule session, la plus prioritaire : applis musique avant navigateurs).
- Si tu lances une **autre** musique pendant le round, GhostFM ne relance pas la sienne par-dessus.
- S'il n'y a **aucune session musique** (ni en lecture ni en pause), rien n'est relancé à la mort.
- Désactiver l'automatisation, désactiver le jeu concerné, ou **fermer la fenêtre** relance la musique éventuellement retenue en pause.
- Le bouton **« Tout reprendre »** sert de secours.
- Les boutons **« Démarrer un round (test) » / « Mort (test) »** testent tout le circuit avec une vraie musique, sans lancer de jeu.

---

## Interface

![Options avancées de GhostFM](docs/screenshot-advanced.png)

- **Écran principal** : état en gros (en attente / round en cours / musique en pause / mort), interrupteur **Automatisation**, cartes **Valorant** et **Counter-Strike 2** activables séparément, bouton **GitHub** (ouvre le dépôt dans le navigateur), sélecteur de langue.
- **Barre de titre maison** : logo GhostFM, boutons réduire / agrandir / fermer néon, fenêtre déplaçable et redimensionnable, double-clic pour agrandir.
- **Options avancées** : notes techniques, boutons de test (démarrer un round, mort, tout reprendre), installation / copie de la config CS2, journal des derniers événements, lien vers le dépôt.
- **Langues** : anglais par défaut, sélecteur dans l'interface pour français, allemand, espagnol, turc, chinois simplifié et russe. Le choix est sauvegardé dans `settings.json` et s'applique à toute l'interface, aux cartes Valorant / CS2 (mise à jour immédiate au changement de langue) et au **journal** (interface + `app.log`).
- **Léger** : l'interface se redessine uniquement quand l'état change ou quand tu interagis (aucune boucle d'animation) : **0 % de GPU et 0 % de CPU au repos**.
- **Journal** : derniers événements, aussi écrits dans `%APPDATA%\GhostFM\app.log`. Les réglages sont dans `%APPDATA%\GhostFM\settings.json`. Au premier lancement, GhostFM récupère automatiquement les réglages de l'ancien dossier `AutoMediaPause` s'il existe.

Dépôt : [github.com/Walkoud/GhostFM](https://github.com/Walkoud/GhostFM).

---

## Démarrage rapide

1. Lance `ghostfm.exe` (construit dans `target\release\ghostfm.exe`).
2. Mets une musique dans Spotify, un navigateur, etc.
3. Lance Valorant ou CS2. C'est tout.

### CS2 : installer la config Game State Integration

CS2 doit envoyer son état à GhostFM sur `http://127.0.0.1:32123/`.

- Dans l'interface : bouton **« Installer la config CS2 »** (cherche CS2 dans les bibliothèques Steam et écrit `gamestate_integration_ghostfm.cfg` dans `...\Counter-Strike Global Offensive\game\csgo\cfg\`, en supprimant l'ancien `gamestate_integration_automediapause.cfg` s'il est présent).
- En ligne de commande : `ghostfm-cli.exe --install-cs2`.
- **Relance CS2** s'il était déjà ouvert pour qu'il charge la config.
- Le bouton **« Copier la config »** copie le texte si tu veux l'installer à la main.

### Valorant

Rien à configurer. GhostFM :

- lit la présence locale du Riot Client (lockfile local) pour savoir si une partie autorisée est en cours (Competitive, Unrated, Swiftplay, Premier, Spike Rush, Custom) ;
- capture l'écran en lecture seule (DXGI Desktop Duplication, 4 images/s) et analyse le HUD (timer, bannière buy phase, bannière fin de round, HUD vivant/mort, scoreboard) ;
- ne tourne que pendant une partie autorisée, et met la détection en pause si la fenêtre Valorant n'est pas au premier plan (la pause automatique de fin de buy phase reste programmée).

Config de référence : Valorant en 16:9, plein écran ou fenêtre sans bordure, HDR et SDR gérés.

---

## Architecture

```
                 +------------------------------+
                 |        Interface egui        |
                 |  (etat, boutons, journal)    |
                 +--------------+---------------+
                                | commandes
                                v
+----------------+   GameEvent   +------------------------------+   pause/reprise   +---------------------------+
| Adaptateur     +-------------->|       AutomationEngine       +------------------>|  WindowsMediaController   |
| Valorant (HUD) |               |  (machine a etats, regles)   |                   |  (GSMTC Windows, sessions |
+----------------+               +------------------------------+                   |   exactes retenues)      |
+----------------+   GameEvent            ^                                         +---------------------------+
| Adaptateur CS2 |------------------------+
| (serveur GSI)  |
+----------------+
```

- `src/core/engine.rs` : **cœur métier**, sans dépendance à Windows ni à un jeu. Types `GameId`, `GameEvent`, `MediaController`, machine à états et tests unitaires. C'est le seul endroit qui décide « pause » ou « reprendre ».
- `src/core/worker.rs` : thread propriétaire du moteur et du contrôleur GSMTC ; reçoit les commandes de l'interface et les événements des adaptateurs.
- `src/media/windows.rs` : implémentation `MediaController` via GSMTC. On retient les objets de session Windows mis en pause pour relancer précisément les mêmes.
- `src/games/cs2.rs` : serveur HTTP local GSI, parseur de payload, détecteur, installation de la config, détection du dossier CS2.
- `src/games/valorant.rs` : adaptateur Valorant. Enveloppe la machine à états HUD et la traduit en `GameEvent`.
- `src/valorant_hud/` : code de détection HUD vendorisé (MIT) depuis `secondjb/valorant-hushed` (capture DXGI, analyse d'image, garde lockfile Riot, machine à états HUD).
- `src/state.rs` : état partagé UI / threads, settings, journal, réveil de la GUI à la demande.
- `src/i18n.rs` : traductions de l'interface, des lignes d'état et du journal (7 langues).
- `src/app.rs` : interface eframe/egui (thème néon inspiré du logo, barre de titre maison, rendu à la demande).

### Ajouter un autre jeu

1. Écrire un adaptateur qui produit des `GameEvent` (`RoundStarted`, `PlayerDied`, `RoundEnded`, `GameInactive`) et les envoie avec `EngineCommand::GameEvent`.
2. Ajouter une variante `GameId` si besoin, et un drapeau d'activation.
3. Le moteur, le contrôle des médias et l'interface n'ont pas besoin d'être modifiés.

---

## Ligne de commande

`ghostfm.exe` est l'interface graphique (pas de fenêtre noire). Les outils console sont dans le compagnon `ghostfm-cli.exe` :

```
ghostfm.exe                              # interface graphique
ghostfm-cli.exe --install-cs2            # installe la config GSI CS2
ghostfm-cli.exe --self-test              # vérifie templates HUD, capture DXGI, serveur GSI CS2 -> moteur
ghostfm-cli.exe --gsmtc-test             # teste réellement pause/reprise sur une session Windows (restaure son état)
ghostfm-cli.exe --hud-watch [secondes]   # observe le HUD Valorant en lecture seule et capture les changements d'état
ghostfm-cli.exe --help
```

Les deux exécutables sont dans `target\release\` et partagent la même bibliothèque (`src/lib.rs`).

## Construire / tester

Prérequis : Rust stable sur Windows 10/11.

```
cargo test
cargo build --release
```

Exécutables release : `target\release\ghostfm.exe` (GUI) et `target\release\ghostfm-cli.exe` (console).

Tests couverts (111 tests) : moteur (tous les cas de figure), parseur/détecteur CS2, détection et installation de la config CS2 (avec nettoyage de l'ancienne config), mapping HUD Valorant -> événements, machine à états HUD (20 images de référence réelles), contrôleur GSMTC (noms lisibles), capture/tonemap HDR, traductions de l'interface et du journal.

---

## Limites et sécurité

- Windows uniquement (GSMTC est l'API officielle des touches multimédia Windows).
- Ne contrôle que les applications qui exposent des sessions multimédia Windows (Spotify, navigateurs, Apple Music, etc.).
- Valorant : la détection repose sur le HUD. Si Riot modifie fortement l'interface, il faudra mettre à jour la partie vendorisée dans `src/valorant_hud/` (les tests de fixtures aident à le voir).
- CS2 : le serveur n'écoute que sur `127.0.0.1`. Si le port 32123 est pris, l'interface affiche l'erreur.
- Aucun accès mémoire, aucune injection DLL, aucun hook, aucune lecture de log de jeu, aucun envoi réseau externe.

---

## Crédits

- Détection HUD Valorant : [secondjb/valorant-hushed](https://github.com/secondjb/valorant-hushed), licence MIT. Voir `THIRD_PARTY_NOTICES.md` et `LICENSE-HUSHED-MIT.txt`.
- Le reste du projet : licence MIT, voir `LICENSE`.
