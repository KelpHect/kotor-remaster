# Generates the material maps for the blog scenes' modules (docs/remaster/pbr.md). Reads the install only; writes to
# the cache folder (default C:\dev-overflow\kotor-lanes\pbr-cache), never into the install or the repo.
param([string]$Out = 'C:\dev-overflow\kotor-lanes\pbr-cache', [string]$Install = 'E:\SteamLibrary\steamapps\common\swkotor',
      [string]$OverrideDir = '', [string]$MaterialsLog = '', [switch]$Force, [string]$Preview = '')
$modules = 'danm13', 'end_m01ab', 'tar_m02aa', 'danm14aa', 'tat_m18aa', 'korr_m36aa', 'manm26ac', 'kas_m23aa', 'unk_m41aa'
$gen = Join-Path $PSScriptRoot 'pbr_gen.py'
$argv = @($gen, '--install', $Install, '--out', $Out, '--modules') + $modules
# Engine logs made with --remaster-debug-materials, comma separated: the textures every object draws, and their classes.
if ($MaterialsLog) { $argv += @('--materials-log') + ($MaterialsLog -split ',') }
if ($OverrideDir) { $argv += @('--override-dir', $OverrideDir) }
if ($Preview) { $argv += @('--preview', $Preview) }
if ($Force) { $argv += '--force' }
python @argv
exit $LASTEXITCODE
