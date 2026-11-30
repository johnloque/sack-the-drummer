# Sack The Drummer 🥁💥

**Sack The Drummer** est un plugin de boîte à rythme VST3 / CLAP codé en Rust avec les frameworks `nih-plug` et `vizia`. 

Conçu spécifiquement pour le genre **Industrial Rave Rock**, ce plugin vise à remplacer un batteur traditionnel par une machine de guerre sonore polyvalente.

## ✨ Fonctionnalités clés

- **Moteur 100% Synthèse Pure :** Aucun sample audio. Tous les sons de batterie sont générés mathématiquement en temps réel pour une flexibilité et une agressivité maximales.
- **8 Éléments Ultra-Expressifs :** Kick, Snare (avec le paramètre métallique *Garageness*), Hi-Hat, High/Low Toms, Crash, Ride et Tambourine/Shaker, chacun avec un fader de niveau (Level) et 3 potards de sculpture automatisables (Decay, Drive, Detonate, Slag/Shrapnel, Scraping, Dislocate…).
- **Architecture Multi-Sorties :** Expose 1 sortie Master Stéréo + 8 sorties stéréo individuelles pour un routage et un traitement séparé directement dans Ableton Live.
- **Séquenceur 16 pas intégré :** Une grille rétro inspirée des groovebox matérielles (TR-707, Tempest) avec gestion de 4 patterns (A, B, C, D) commutables à la volée via des notes MIDI externes.
- **Traitement Global & Humanisation :** Saturation rave globale, filtres HP/LP, un moteur de Groove/Swing aléatoire, et la macro **Artillery** pour passer d'un jeu feutré à l'impact d'un batteur punk qui cogne de toutes ses forces.
- **Real-Time Lock-Free :** Séparation stricte entre l'interface graphique (`vizia`) et la boucle audio (`nih-plug`). Aucun freeze ni craquement dans votre DAW.

## 🎹 Changer de pattern par MIDI

Les notes MIDI reçues par la piste du plugin choisissent le pattern actif (noms de notes Ableton, Do central = C3) :

| Note | Pattern |
|------|---------|
| C1   | A       |
| C#1  | B       |
| D1   | C       |
| D#1  | D       |

- C'est la **dernière note reçue** qui fixe le pattern : il tourne en boucle jusqu'à la note suivante. Inutile de tenir la note.
- Le changement n'est pas quantifié : le nouveau pattern démarre au pas de 16e suivant. Placez les notes au début des mesures pour des transitions propres.
- Les autres notes sont ignorées.
- Dans Ableton : dessinez ces notes dans un clip MIDI sur la piste du plugin, ou jouez-les en direct (piste armée, clavier MIDI ou clavier de l'ordinateur avec la touche `M`).

## 📦 Installation (macOS Apple Silicon)

Version bêta : seuls les Mac Apple Silicon (M1, M2, M3…) sont pris en charge pour l'instant.

1. Téléchargez le zip de la dernière version dans les [Releases](https://github.com/johnloque/sack-the-drummer/releases) :
   - `…-VST3.zip` pour Ableton Live (et la plupart des DAW) ;
   - `…-CLAP.zip` pour Bitwig ou Reaper.
2. Décompressez-le (double-clic) et copiez le plugin dans le dossier des plugins de votre compte :
   - `Sack The Drummer.vst3` → `~/Library/Audio/Plug-Ins/VST3/`
   - `Sack The Drummer.clap` → `~/Library/Audio/Plug-Ins/CLAP/`

   (Dans le Finder : menu **Aller** → **Aller au dossier…** puis collez le chemin. Créez le dossier s'il n'existe pas.)
3. **Débloquez le plugin.** Il n'est pas signé par un compte développeur Apple, alors macOS le bloque. Ouvrez le **Terminal** et collez la commande correspondante, une seule fois :
   ```bash
   xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/VST3/"Sack The Drummer.vst3"
   xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/"Sack The Drummer.clap"
   ```
4. Relancez votre DAW. Dans Ableton : **Préférences → Plug-ins**, activez **Utiliser les dossiers système VST3**, puis **Rescan** si besoin. Le plugin apparaît dans *Plug-ins → johnloque → Sack The Drummer*.

### Prise en main rapide
- Chargez le plugin sur une piste MIDI et lancez la lecture : le séquenceur suit le tempo et la position du DAW.
- Cliquez sur les pas de la grille pour les activer. Un deuxième clic sur un pas de Hi-Hat, Crash ou Ride crée un *choke* (étouffement), sur un pas de Snare un *roll*. Un clic de plus éteint le pas.
- La rangée d'accents (en bas) renforce tous les sons du pas.
- Cliquez sur le nom d'une voix pour la couper (mute).
- Potards : glissez verticalement. Faders de niveau : glissez horizontalement. **Maj** pour un réglage fin ; **double-clic**, **clic droit** ou **Cmd + clic** pour revenir à la valeur par défaut.
- Sorties séparées : dans Ableton, créez des pistes audio avec *Audio From* → Sack The Drummer → la sortie de la voix voulue.

## 💬 Retours

Un bug, un son qui vous plaît ou pas, une idée ? Ouvrez une [Issue](https://github.com/johnloque/sack-the-drummer/issues) en précisant votre DAW, votre version de macOS et, si possible, les étapes pour reproduire le problème.

## 🛠️ Pile Technique & Dépendances

- **Langage :** Rust (Édition 2021)
- **Framework Audio :** `nih-plug` (wrappers VST3 et CLAP)
- **Framework GUI :** `vizia` (Layout type CSS, optimisé pour l'audio)

## 🚀 Installation & Compilation (Développement)

### Prerequis
Assurez-vous d'avoir installé la chaîne de compilation Rust standard via [rustup](https://rustup.rs).

### Cloner le projet
```bash
git clone https://github.com/johnloque/sack-the-drummer.git
cd sack-the-drummer
```

### Commandes de build
Pour vérifier la syntaxe et s'assurer que le compilateur est satisfait :
```bash
cargo check
```

Pour compiler le plugin en mode de développement :
```bash
cargo build
```

Pour générer le bundle final **VST3** optimisé (production/test dans Ableton) :
```bash
cargo bundle --release
```
Le fichier `.vst3` généré se trouvera dans le dossier `target/bundled/`. Vous n'aurez plus qu'à le copier ou créer un lien symbolique vers votre dossier de plugins VST3 système pour qu'Ableton Live puisse le scanner.

## 📁 Structure du Projet

- `PRD.md` : Le cahier des charges fonctionnel et artistique complet.
- `CLAUDE.md` : Les règles d'architecture et consignes pour l'agent IA (Claude Code / Cursor).
- `ROADMAP.md` : Le suivi étape par étape du développement du projet.
- `src/` : Le code source Rust (Moteur DSP, Séquenceur, et interface Vizia).

## 🙏 Crédits

Polices d'interface, toutes sous [SIL Open Font License 1.1](assets/fonts/) : Barlow Condensed, Electrolize, Rajdhani, Saira Stencil One et Share Tech Mono.

Construit avec [nih-plug](https://github.com/robbert-vdh/nih-plug) et [vizia](https://github.com/vizia/vizia).

## 📄 Licence
Distribué sous licence [GNU GPL v3 ou ultérieure](LICENSE) (imposée par les bindings VST3 de nih-plug).
