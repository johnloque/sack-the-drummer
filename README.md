# Sack The Drummer 🥁💥

**Sack The Drummer** est un plugin de boîte à rythme VST3 codé en Rust avec les frameworks `nih-plug` et `vizia`. 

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

## 🛠️ Pile Technique & Dépendances

- **Langage :** Rust (Édition 2021)
- **Framework Audio :** `nih-plug` (wrapper VST3)
- **Framework GUI :** `vizia` (Layout type CSS, optimisé pour l'audio)

## 🚀 Installation & Compilation (Développement)

### Prerequis
Assurez-vous d'avoir installé la chaîne de compilation Rust standard via [rustup](https://rustup.rs).

### Cloner le projet
```bash
git clone https://github.com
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

## 📄 Licence
Distribué sous licence [GNU GPL v3 ou ultérieure](LICENSE) (imposée par les bindings VST3 de nih-plug).
