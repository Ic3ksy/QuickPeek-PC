# QuickPeek

Aperçu rapide de fichiers pour Windows, à la manière d'« Aperçu » sur macOS : sélectionne un fichier dans l'Explorateur (ou une icône du Bureau), appuie sur **Espace**, son contenu s'affiche. **Espace** ou **Échap** referme l'aperçu.

Conçu pour être le plus léger possible : un seul exécutable (~9 Mo) sans dépendance à installer, un processus résident d'environ 6 Mo, et une fenêtre d'aperçu lancée uniquement à la demande.

## Formats pris en charge

| Type | Formats | Affichage |
|---|---|---|
| Texte et code | la plupart des fichiers texte | coloration syntaxique, numéros de ligne |
| Logs | `.log`, `.log.1`… | fin du fichier, couleurs par niveau, filtres, suivi en direct (voir ci-dessous) |
| Données structurées | JSON, YAML, XML | arbre repliable (voir ci-dessous) |
| Markdown | `.md` | rendu formaté (bouton **Source** pour le texte brut) |
| Tableaux | CSV, TSV, XLSX, XLS, XLSM, XLSB, ODS | tableau, un onglet par feuille |
| 3D | STL, OBJ | rotation à la souris, zoom à la molette |
| Images | PNG, JPEG, GIF, BMP, WebP, ICO | zoom et déplacement, orientation EXIF respectée |
| SVG | SVG | image et code côte à côte |
| PDF | PDF | pages rendues par Windows, `Ctrl`+molette pour zoomer |
| Documents Word | DOCX | titres, gras/italique, listes, tableaux, liens (images non affichées) |
| Archives | ZIP (et JAR, APK, PPTX, EPUB…), TAR, TAR.GZ | tableau des fichiers |

## Interface

Chaque aperçu a le même cadre : un en-tête avec le nom du fichier et un bouton d'action, une barre d'outils propre au type de fichier, puis le contenu, et une barre d'état en bas.

- **Bouton d'en-tête :** « Ouvrir avec *<application associée>* » ouvre le fichier dans son application par défaut (ou affiche la boîte « Ouvrir avec… » s'il n'y en a pas). Pour une archive, il devient « Décompresser ».
- **JSON / YAML / XML :**
  - « Tout déplier », « Tout replier », « Niv. 2/3/4 » pour choisir la profondeur ;
  - recherche (Entrée : résultat suivant, avec compteur) ;
  - un clic sur une clé copie son chemin (`services.gitea.environment[0]`), un double-clic sur une valeur copie la valeur ;
  - « Brut » affiche le texte source coloré.
- **Archives :** colonnes Nom, Taille, Compressé et Modifié, dossiers avec leur nombre de fichiers, filtre par nom. « Décompresser » extrait dans un dossier à côté de l'archive (`nom`, `nom 2`…) puis l'ouvre.
- **Logs :** s'ouvrent sur la **fin** du fichier (les 8 derniers Mo, même pour un log de plusieurs Go).
  - Chaque ligne est colorée selon son niveau (erreur, avertissement, info, debug) ; les traces de pile héritent du niveau de la ligne qui les précède, et les erreurs sont teintées en rouge.
  - Quatre boutons, avec leur compteur, affichent ou masquent chaque niveau ; le champ « Filtrer les lignes… » ne garde que les lignes qui contiennent le texte (sans tenir compte des majuscules ni des accents) et le surligne.
  - « Suivre » relit le fichier toutes les 0,7 s et descend sur les nouvelles lignes, comme `tail -f`. Un double-clic sur une ligne la copie.
- **Markdown :** titres, listes, cases à cocher, code coloré, tableaux, citations. Les images distantes ne sont pas chargées.

## Utilisation

Lance `quickpeek.exe` : une icône (un œil sur fond bleu) apparaît dans la zone de notification. Sous Windows 11 elle est rangée dans le menu de débordement `^` ; épingle-la dans Paramètres, Personnalisation, Barre des tâches. Son menu clic droit propose :

- **Démarrer avec Windows** : ajoute ou retire QuickPeek du lancement de ta session (clé `Run` de ton compte, sans droits administrateur). Le chemin de l'exécutable est mémorisé : copie-le d'abord à un emplacement stable.
- **Quitter**.

La fenêtre d'aperçu s'ouvre aussi directement avec `quickpeek.exe --view <chemin>`.

### Explorateur avec plusieurs onglets

Les onglets d'une fenêtre de l'Explorateur partagent le même identifiant de fenêtre. QuickPeek repère l'onglet actif d'après le titre de la fenêtre, qui commence par le nom du dossier de l'onglet. Si deux onglets portent le même nom de dossier, il ne peut pas les distinguer et prend le premier.

## Compilation

Prérequis : [Rust](https://rustup.rs) et les Build Tools Visual Studio (charge de travail « Développement Desktop en C++ », qui fournit aussi le compilateur de ressources pour l'icône).

```bash
cargo build --release
```

L'exécutable est produit dans `target\release\quickpeek.exe`. Le runtime Visual C++ est intégré (`.cargo/config.toml`), donc l'exécutable se copie tel quel sur un autre poste. L'icône se change en remplaçant `assets/icon.ico`.

## Diagnostic

- **Plantage de l'aperçu :** la cause est écrite dans `%TEMP%\quickpeek-crash.log`.
- **Espace sans effet :** crée un fichier vide `%TEMP%\quickpeek-debug.log`. Le hook y notera les onglets vus et celui choisi. Sans ce fichier, rien n'est écrit.

## Limites connues

- Seuls l'Explorateur et le Bureau sont gérés (pas les boîtes de dialogue « Ouvrir »/« Enregistrer »). Sur le Bureau, Espace n'est pris que si une icône a le focus.
- Pas de 7z, RAR, TIFF, HEIC.
- Les GIF animés n'affichent que la première image.
- Un tar.gz doit être lu en entier pour lister son contenu ; les archives tar n'ont pas de taille compressée par fichier.
- Le texte des SVG utilise les polices de `C:\Windows\Fonts`.
- La fenêtre garde la barre de titre native de Windows.
