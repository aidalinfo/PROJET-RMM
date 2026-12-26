# Note d'étude : source d'image sur Windows Server Core sans GPU (#334)

Cette note compare les sources d'image possibles pour la prise en main d'un Windows Server Core sans GPU, et
propose l'essai qui permettra de choisir. Étude du 26/12/2026, sans correctif. **Aucune piste ci-dessous n'a
été essayée sur un vrai Server Core**, sauf la capture GDI de l'agent 0.17.17 (recette du 23/12/2026, #334).

Origine de chaque affirmation : **[relevé]** recette du 23/12 ; **[code]** notre dépôt ou un dépôt public,
`fichier:ligne` ; **[doc]** documentation Microsoft ; **[témoignage]** propos d'un tiers ;
**[hypothèse]** déduction non vérifiée. Liens et commits en
fin de note, consultés le 26/12/2026.

## 1. Ce que la recette du 23/12 ne dit pas

L'écran ne montrait que **l'invite de commandes**, sur le fond noir de Server Core. « Zéro pixel non noir » a donc
deux lectures : GDI ne voit rien du tout, ou GDI ne voit pas *cette fenêtre*. Deux indices favorisent la seconde :

- **[témoignage]** Un développeur de MeshCentral a constaté sur Core 2022 que la prise en main montre les fenêtres
  lancées ensuite, mais pas l'invite initiale ([M1], fermé sans correctif). MeshAgent capture lui aussi par
  `BitBlt` (`tile.cpp:500`, [M2]). Sa configuration est peu décrite.
- **[code]** Les fenêtres de console de Windows sont créées avec le style « superposé », `WS_EX_LAYERED`
  (`window.cpp:36` et `:994`, [T1]). Source publique actuelle : le `conhost.exe` de Server 2022 est plus ancien.

## 2. Causes possibles, de la plus à la moins probable

| # | Cause | Pour | Contre, ou manque |
|---|---|---|---|
| C1 | GDI voit l'écran, mais pas les fenêtres de console (superposées, sans compositeur) | les deux indices du § 1 | **[doc]** `CAPTUREBLT` inclut les fenêtres superposées [D1], or cette variante rend aussi 0 **[relevé]**. À départager : essai E1 |
| C2 | Sans compositeur, GDI ne relit rien de l'affichage, quelle que soit la fenêtre | quatre variantes à 0, `dwm.exe` absent **[relevé]** | contredit par le témoignage [M1]. Essai E1 |
| C3 | La lecture est refusée à notre assistant (`SYSTEM`) et non à l'utilisateur | aucun indice direct | session, station et bureau corrects, `BitBlt` réussit **[relevé]**. Essai E2 |
| — | Mauvaise session ou mauvais bureau | — | **écarté** : session 1, `WinSta0`, `Default` **[relevé]** |
| — | Encodeur, relais ou visionneuse | — | **écarté** : le noir est compté avant l'encodage (`probe.rs`, `pipeline.rs`) **[code]** |

**Le compositeur (DWM).** La documentation générale dit que DWM est toujours actif depuis Windows 8 et
Server 2012, sur toutes les éditions [D2]. Le code de la console Windows dit le contraire pour notre cas : il gère
les « scenarios without a DWM (like Core Server SKU) » (`windowproc.cpp:363`, [T2]). Avec `dwm.exe` absent du relevé, on
retient que Server Core tourne sans DWM. Cela n'explique pas à lui seul le noir.

**Direct3D.** `0x887a0004` est `DXGI_ERROR_UNSUPPORTED`. L'agent n'atteint `D3D11CreateDevice` qu'après avoir trouvé
la sortie d'écran (`Duplication::open`) **[code]** : l'écran est bien connu de DXGI, c'est le périphérique qui manque. L'absence de `d3d10warp.dll`, notée dans #334, est cohérente avec ce code ; E2 la vérifie.

## 3. Sources d'image envisageables

| Source | Faisabilité sur Core sans GPU | Droits et sécurité | Charge | Licence |
|---|---|---|---|---|
| **A. GDI, plus lecture fenêtre par fenêtre** (`GetWindowDC` + `BitBlt`) pour les seules fenêtres manquantes | Inconnue, E2 la mesure. Sans objet si C2 est vraie partout | Ceux d'aujourd'hui. Recomposer l'ordre et le découpage des fenêtres sans montrer une fenêtre masquée | moyenne | aucune dépendance |
| **B. `PrintWindow`** | Inconnue, E2. La console ne traite pas `WM_PRINTCLIENT` (`windowproc.cpp`, [T2]) : résultat douteux **[hypothèse]** | Comme A. Appel **synchrone** [D3] : une fenêtre figée bloquerait la capture, il faut un fil à part et un délai | moyenne | aucune dépendance |
| **C. Tampon de la console** (`ReadConsoleOutput`) | Probable pour le texte, E2. Ne montre ni le Gestionnaire des tâches, ni le Bloc-notes, ni l'écran de connexion | `AttachConsole` : une seule console par processus [D4], donc un processus dédié. Attaché, il reçoit les Ctrl+C de la console et doit les ignorer | grosse : rendu du texte, police, position | aucune dépendance. API maintenue mais déconseillée pour du neuf [D5] |
| **D. DXGI + WARP** | **Très improbable** : `DuplicateOutput` ne prend pas en charge les modes sans DWM [D6]. Fournir WARP corrigerait `D3D11CreateDevice`, pas l'étape suivante | DLL tierce chargée dans un processus `SYSTEM` : chemin complet, dossier protégé, signature vérifiée | moyenne, plus une DLL à livrer et à suivre | voir ci-dessous |
| **E. Windows.Graphics.Capture** | **Très improbable** : exige un périphérique Direct3D 11 [D7] ; dépend du compositeur et ne voit pas le bureau sécurisé (ADR 0006) | Bordure jaune et choix par l'utilisateur dans le parcours normal [D7] | moyenne | aucune dépendance |
| **F. Pilote d'affichage virtuel (IddCx)** | Inconnue. Ajoute un **autre** écran, dont l'image arrive par une surface DirectX [D8] : ne recopie pas l'écran existant | Pilote installé sur un serveur de production, surface d'attaque durable | très grosse | Server 2016 et suivants refusent les pilotes signés par simple attestation : tests HLK exigés [D9] |

**`d3d10warp.dll`, peut-on l'ajouter légalement ?**

- **Paquet NuGet `Microsoft.Direct3D.WARP` : oui, depuis le 02/12/2026.** La version 1.0.23 est la première
  redistribuable [D10]. La DLL se place dans un sous-dossier, se charge par son chemin complet et doit être plus récente
  que celle de Windows ; le cas où Windows n'en a aucune n'est pas décrit.
- La licence [D11] impose de faire accepter aux utilisateurs des conditions au moins aussi protectrices, d'indemniser
  Microsoft, et de ne pas placer la DLL sous une licence à code ouvert. La joindre à un produit libre serait une
  **décision du commanditaire**, avec avis juridique.
- **Fonctionnalité de Windows : non établi.** « App Compatibility » (`ServerCore.AppCompatibility`) ajoute l'explorateur, la
  MMC et d'autres outils ; sa liste publiée ne cite ni WARP ni DWM [D12].
- Copier la DLL d'un autre Windows : à exclure, Microsoft demande de distribuer celle du paquet et non la copie du système [D10].

**Autres outils libres** (lecture seule, aucun code repris) :

| Outil | Capture | Cas Server Core |
|---|---|---|
| MeshAgent [M2] | GDI, `SRCCOPY` seul (`tile.cpp:500`) ; un essai DXGI/WARP est resté en commentaire (`kvm.c:1487-1593`) | écran noir signalé, fermé sans correctif [M1] ; contournement évoqué : ouvrir une session RDP depuis le navigateur |
| RustDesk [R1] | DXGI (`dxgi/mod.rs:229`), et GDI avec `CAPTUREBLT` (`dxgi/gdi.rs:101`) | rien trouvé |
| UltraVNC [U1], TigerVNC [V1] | GDI, `CAPTUREBLT` en option (`vncdesktop.cpp:1731` ; `DeviceFrameBuffer.cxx:107`) | rien trouvé |

Aucun de ces outils ne montre de solution. « Rien trouvé » vient d'une recherche par mots-clés, pas d'un audit.

## 4. Recommandation

**Jouer l'essai du § 5 avant d'écrire une capture de remplacement, et afficher un message clair sans attendre.**

| Résultat de l'essai | Suite |
|---|---|
| D'autres fenêtres sont visibles, et A ou B lit la console | compléter GDI par cette lecture, pour les seules fenêtres de console |
| D'autres fenêtres sont visibles, mais ni A ni B ne lit la console | garder GDI et le message, puis décider si C vaut sa charge |
| Rien n'est visible, même en compte utilisateur | pas de source d'image raisonnable : message, et renvoi vers le terminal |
| Visible en compte utilisateur, noir pour l'agent | C3 : reprendre l'étude des droits de l'assistant |

Ne pas engager D, E ni F : la documentation leur est défavorable, et D et F ajoutent un composant privilégié.

## 5. Essai sur un vrai Server Core

Même VM que le 23/12, **agent 0.17.17 déjà installé**. Aucun nouveau binaire, réglage de sécurité ni pilote.

### E1 : GDI voit-il une autre fenêtre ? (environ 5 minutes)

1. Fermer la prise en main. Dans noVNC, depuis l'invite : `notepad`, `taskmgr`, puis `start cmd` (seconde
   invite). Placer les fenêtres pour que le Bloc-notes (fond blanc) et une partie des deux invites soient visibles.
2. `del C:\ProgramData\rmm\logs\desktop-helper.log`
3. Ouvrir la prise en main 10 s. Capturer **les deux** images : visionneuse et noVNC.
4. `findstr non_noirs C:\ProgramData\rmm\logs\desktop-helper.log`

| Hypothèse | `non_noirs_captureblt` et `non_noirs_srccopy` | Visionneuse |
|---|---|---|
| C1 | nettement supérieurs à 0 | Bloc-notes visible, **les deux invites absentes** (une seule absente : noter laquelle, le style superposé n'explique alors pas tout) |
| C2 ou C3 | 0 | noire (E2 départage) |
| ni l'une ni l'autre | nettement supérieurs à 0 | tout est visible, invite comprise : relever ce qui a changé depuis le 23/12 |

### E2 : qui voit quoi ? (environ 10 minutes)

Laisser les fenêtres de E1 ouvertes. Créer sur le serveur `C:\recette\sonde.ps1` avec le contenu de l'annexe, puis, dans
l'invite : `start powershell -NoProfile -File C:\recette\sonde.ps1`. Joindre `C:\recette\sonde.txt` à #334. Le script
n'écrit que des nombres, des noms de classes de fenêtres et des codes, jamais de texte ni d'image de l'écran.
Si la stratégie d'exécution le refuse, **ne pas la modifier** : le signaler.

| Ligne | Lecture |
|---|---|
| `ecran` | supérieur à 0 alors que E1 donnait 0 : C3. À 0 aussi : C2 |
| `fenetre ConsoleWindowClass` | `superpose=True` appuie C1 ; `dc` supérieur à 0 : A lit la console ; `pw0` ou `pw2` supérieur à 0 : B la lit |
| `fenetre Notepad` | témoin : `dc` doit être élevé si GDI fonctionne |
| `console` | supérieur à 0 : C lit le texte de l'invite, sous ce compte |
| `d3d10warp`, `dwm_exe`, `warp` | attendu `False`, processus absent, et un code d'échec. `warp=0x00000000` contredirait l'absence de WARP |

`-1` signifie que l'appel a échoué, `0` qu'il a réussi sans pixel visible.

## 6. En attendant : un message au lieu d'un écran noir muet

Texte proposé (FR et EN dans les fichiers i18n) : « L'appareil n'envoie qu'une image noire. Ce cas est connu sur
Windows Server Core sans carte graphique. Le clavier et la souris restent transmis ; vous pouvez aussi utiliser le terminal. »
Le renvoi au terminal n'apparaît que si le technicien y a droit. Le terminal n'a pas de recette consignée sur
Server Core : à vérifier avant de publier ce texte. Un écran peut être noir pour une autre raison : le message
constate, il n'affirme pas la cause.

| | **M-console** : la visionneuse examine l'image décodée | **M-agent** : l'agent envoie un contrôle `capture_black { black }` |
|---|---|---|
| Protocole | inchangé | un message de plus, agent vers navigateur ; ni `PROTOCOL_VERSION` ni `VIDEO_FRAME_VERSION` ne changent |
| Agents déjà installés | **couverts** | non couverts, silence comme aujourd'hui |
| Ancien relais | sans effet | **la session est fermée** : un contrôle inconnu est « illisible » (`leg.rs:241`), et le relais ferme (`lib.rs:1389`) |
| Ancienne console | sans objet | message ignoré (`desktop-frames.ts:277`) |
| Agents IA (MCP) | non couverts | exploitable par le relais |

**Choix proposé : M-console d'abord.** Examiner l'image entière, sans la réduire (une invite ne compte que
quelques pixels clairs), sur image clé et seulement tant que l'écran est présumé noir ; seuil de quelques niveaux,
car le décodage vidéo peut arrondir ; affichage après 2 s de noir, retrait à la première image visible.

**M-agent ensuite, seulement si l'agent a une cause à transmettre.** `BlackEpisode` (`watch.rs`) signale l'ouverture de
l'épisode ; il faudrait aussi signaler sa fin, et renvoyer l'état à chaque `request_keyframe`, pour les spectateurs qui
arrivent. **Le serveur se déploie avant les agents, sans exception** : la poignée de main ne compare que la version
du protocole (`handshake.rs:140`), elle n'arrêterait pas un agent plus récent porteur de ce message.

## 7. Lots proposés

| Lot | Contenu | Dépend de | Preuve |
|---|---|---|---|
| L1 | M-console : détection et message FR/EN | — | tests unitaires : noir, presque noir, invite de quelques pixels, retour d'image ; recette sur Core |
| L2 | Essais E1 et E2, résultats dans `docs/recette/lot-x86_64-windows.md` | — | `sonde.txt` et journal joints à #334 |
| L3 | Relevé de l'agent complété : par classe de fenêtre, lecture A et B sous `SYSTEM` | L2 positif | journal sur Core ; aucun contenu d'écran |
| L4 | Lecture complémentaire retenue, active seulement si DWM est absent, avec ADR | L3 positif | composition testée sous Linux ; recette Core, bureau sécurisé, non-régression Windows 10/11 |
| L5 | M-agent, serveur et console, puis agents dans une version suivante | besoin confirmé | tests du protocole, du relais et de la compatibilité |

L1 et L2 sont indépendants et peuvent partir tout de suite. Si L2 est négatif, #334 se conclut par L1 et une limite documentée.

## Annexe : `sonde.ps1`

Script écrit pour cette note, **jamais exécuté à ce jour** : une erreur de script n'est pas un résultat d'essai.

```powershell
$src = @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Sonde {
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct Bih {
    public int Size, W, H; public short Planes, Bits; public int Comp, Img, X, Y, Used, Imp; }
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int i);
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetWindowDC(IntPtr h);
  [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr dc, ref Bih i, uint u, out IntPtr bits, IntPtr s, uint o);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern bool GdiFlush();
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint rop);
  [DllImport("d3d11.dll")] static extern int D3D11CreateDevice(IntPtr a, int type, IntPtr sw, uint fl, IntPtr lv, uint n,
    uint sdk, out IntPtr dev, IntPtr got, out IntPtr ctx);
  [DllImport("kernel32.dll")] static extern bool FreeConsole();
  [DllImport("kernel32.dll")] static extern bool AttachConsole(uint pid);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateFileW(string n, uint a, uint s, IntPtr sa,
    uint c, uint f, IntPtr t);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool ReadConsoleOutputCharacterW(IntPtr h,
    [Out] char[] b, uint n, uint coord, out uint read);

  // Pixels non noirs après le dessin ; -1 si l'appel échoue.
  static int Count(int w, int h, Func<IntPtr, bool> draw) {
    Bih i = new Bih(); i.Size = 40; i.W = w; i.H = -h; i.Planes = 1; i.Bits = 32;
    IntPtr bits, dc = CreateCompatibleDC(IntPtr.Zero);
    IntPtr bmp = CreateDIBSection(dc, ref i, 0, out bits, IntPtr.Zero, 0);
    if (bmp == IntPtr.Zero) { DeleteDC(dc); return -1; }
    IntPtr old = SelectObject(dc, bmp); int n = -1;
    if (draw(dc)) {
      GdiFlush(); int[] px = new int[w * h]; Marshal.Copy(bits, px, 0, px.Length); n = 0;
      foreach (int p in px) if ((p & 0xFFFFFF) != 0) n++;
    }
    SelectObject(dc, old); DeleteObject(bmp); DeleteDC(dc); return n;
  }
  public static string Screen() {
    int w = GetSystemMetrics(0), h = GetSystemMetrics(1); IntPtr s = GetDC(IntPtr.Zero);
    int a = Count(w, h, d => BitBlt(d, 0, 0, w, h, s, 0, 0, 0x40CC0020));
    int b = Count(w, h, d => BitBlt(d, 0, 0, w, h, s, 0, 0, 0x00CC0020));
    ReleaseDC(IntPtr.Zero, s);
    return "ecran " + w + "x" + h + " captureblt=" + a + " srccopy=" + b;
  }
  public static string[] Windows() {
    List<string> o = new List<string>();
    EnumWindows((hw, l) => {
      Rect r; if (!IsWindowVisible(hw) || IsIconic(hw) || !GetWindowRect(hw, out r)) return true;
      int w = r.R - r.L, h = r.B - r.T; if (w <= 0 || h <= 0 || w > 8192 || h > 8192) return true;
      StringBuilder c = new StringBuilder(256); GetClassNameW(hw, c, 256);
      IntPtr s = GetWindowDC(hw); int dc = Count(w, h, d => BitBlt(d, 0, 0, w, h, s, 0, 0, 0x00CC0020)); ReleaseDC(hw, s);
      o.Add("fenetre " + c + " " + w + "x" + h + " superpose=" + ((GetWindowLongW(hw, -20) & 0x80000) != 0) + " dc=" + dc
        + " pw0=" + Count(w, h, d => PrintWindow(hw, d, 0)) + " pw2=" + Count(w, h, d => PrintWindow(hw, d, 2)));
      return true; }, IntPtr.Zero);
    return o.ToArray();
  }
  public static string Warp() {
    IntPtr d, c; int hr = D3D11CreateDevice(IntPtr.Zero, 5, IntPtr.Zero, 0, IntPtr.Zero, 0, 7, out d, IntPtr.Zero, out c);
    if (d != IntPtr.Zero) Marshal.Release(d); if (c != IntPtr.Zero) Marshal.Release(c);
    return "warp=0x" + hr.ToString("x8");
  }
  // Nombre de caractères visibles au début du tampon de la console `pid`. Détache le script de la sienne.
  public static string Cells(uint pid) {
    FreeConsole(); if (!AttachConsole(pid)) return "console=-1 erreur AttachConsole";
    IntPtr h = CreateFileW("CONOUT$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
    char[] b = new char[8000]; uint n; int k = 0;
    bool ok = ReadConsoleOutputCharacterW(h, b, 8000, 0, out n);
    for (int i = 0; ok && i < n; i++) if (b[i] > ' ') k++;
    FreeConsole(); return "console=" + (ok ? k : -1);
  }
}
'@
$out = 'C:\recette\sonde.txt'
Add-Type -TypeDefinition $src
$me = (Get-Process -Id $PID).SessionId
$lines = @("session=$me d3d10warp=$(Test-Path $env:windir\System32\d3d10warp.dll) dwm_exe=$(Test-Path $env:windir\System32\dwm.exe) dwm_processus=$(@(Get-Process dwm -ErrorAction SilentlyContinue).Count)")
$lines += [Sonde]::Screen()
$lines += [Sonde]::Windows()
$lines += [Sonde]::Warp()
Set-Content -Path $out -Value $lines -Encoding UTF8
$cmd = Get-Process cmd -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $me } | Select-Object -First 1
if ($cmd) { $cells = [Sonde]::Cells([uint32]$cmd.Id) } else { $cells = 'console=absente (aucun cmd.exe)' }
Add-Content -Path $out -Value $cells -Encoding UTF8
```

## Sources

Documentation et annonces Microsoft, consultées le 26/12/2026 :

- [D1] [BitBlt](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-bitblt)
- [D2] [Desktop Window Manager is always on](https://learn.microsoft.com/en-us/windows/win32/w8cookbook/desktop-window-manager-is-always-on)
- [D3] [PrintWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-printwindow)
- [D4] [AttachConsole](https://learn.microsoft.com/en-us/windows/console/attachconsole)
- [D5] [ReadConsoleOutput](https://learn.microsoft.com/en-us/windows/console/readconsoleoutput)
- [D6] [IDXGIOutput1::DuplicateOutput](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput)
- [D7] [Screen capture](https://learn.microsoft.com/en-us/windows/uwp/audio-video-camera/screen-capture)
- [D8] [Indirect display driver overview](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/indirect-display-driver-model-overview)
- [D9] [Driver signing offerings](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/driver-signing-offerings)
- [D10] [WARP is now redistributable](https://devblogs.microsoft.com/directx/warp-is-now-redistributable-with-your-windows-applications/)
  et [guide WARP](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/directx-warp)
- [D11] [Licence de Microsoft.Direct3D.WARP 1.0.23](https://www.nuget.org/packages/Microsoft.Direct3D.WARP/1.0.23/License)
- [D12] [App Compatibility Feature on Demand](https://learn.microsoft.com/en-us/windows-server/get-started/server-core-app-compatibility-feature-on-demand)

Dépôts publics, lus sans reprise de code (CDC §4.2) :

- [T1], [T2] `microsoft/terminal` `105bb39c99541ebe0e3a52ba4e8815b6d2bac2b9`, `src/interactivity/win32/window.cpp` et
  `windowproc.cpp`
- [M1] [MeshCentral #3454](https://github.com/Ylianst/MeshCentral/issues/3454)
- [M2] `Ylianst/MeshAgent` `0e6b4f7fea6c88ad1978206550d202a7f33741c5`, `meshcore/KVM/Windows/tile.cpp` et `kvm.c`
- [R1] `rustdesk/rustdesk` `ed3a5708764a053edf9906800aafa23fe88a3288`, `libs/scrap/src/dxgi/`
- [U1] `ultravnc/UltraVNC` `2b72d127df4e2d3b1ed6202c64993bf29c6cc1af`, `winvnc/winvnc/vncdesktop.cpp`
- [V1] `TigerVNC/tigervnc` `79a35c58fb0240c87ba7cca8815659526040cb9d`, `win/rfb_win32/DeviceFrameBuffer.cxx`
