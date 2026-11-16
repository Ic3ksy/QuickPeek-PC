# QuickPeek

Aperçu rapide de fichiers pour Windows, à la manière d'« Aperçu » sur macOS : sélectionne un fichier dans l'Explorateur, appuie sur **Espace**, son contenu s'affiche. **Espace** ou **Échap** referme l'aperçu.

Conçu pour être le plus léger possible : un seul exécutable (~9 Mo) sans dépendance, un processus résident d'environ 6 Mo, et une fenêtre d'aperçu lancée uniquement à la demande.

## Formats pris en charge

| Type | Formats | Affichage |
|---|---|---|
| Texte et code | la plupart des fichiers texte | coloration syntaxique |
| Données structurées | JSON, YAML, XML | arbre repliable (`Tab` : vue brute) |
| Markdown | `.md` | rendu formaté (`Tab` : source) |
| Tableaux | CSV, TSV, XLSX, XLS, XLSM, XLSB, ODS | tableau, un onglet par feuille |
| 3D | STL, OBJ | rotation à la souris, zoom à la molette |
| Images | PNG, JPEG, GIF, BMP, WebP, ICO | zoom et déplacement |
| SVG | SVG | image et code côte à côte |
| PDF | PDF | pages rendues par Windows, `Ctrl`+molette pour zoomer |
| Archives | ZIP, JAR, APK, TAR, TAR.GZ… | arbre des fichiers |

## Utilisation

Lance `quickpeek.exe` : une icône apparaît dans la zone de notification (menu de débordement `^` sous Windows 11). Son menu clic droit propose « Démarrer avec Windows » et « Quitter ».

Pour ouvrir un fichier directement : `quickpeek.exe --view <chemin>`.

## Compilation

Prérequis : [Rust](https://rustup.rs) et les Build Tools Visual Studio (charge de travail « Développement Desktop en C++ »).

```bash
cargo build --release
```

L'exécutable est produit dans `target\release\quickpeek.exe`.

## Limites connues

- Seules les fenêtres de l'Explorateur sont gérées (pas le Bureau).
- Pas de 7z, RAR, TIFF, HEIC.
- Les GIF animés n'affichent que la première image.
