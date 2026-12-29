# Takes what is new upstream into our branch, checks it, builds it and installs it. See FORK.md.
param([switch]$Force)
$target = 'C:\t-smooth'  # short: the linker does not open long paths
Set-Location (Split-Path $PSScriptRoot)

function Stop-Here($text) { Write-Host $text -ForegroundColor Red; exit 1 }

if (git status --porcelain) { Stop-Here 'Есть незакоммиченные изменения. Сначала закоммитьте их.' }
if ((git branch --show-current) -ne 'nitdroid') { Stop-Here 'Нужна ветка nitdroid: git switch nitdroid' }
git fetch --quiet upstream russian
if ($LASTEXITCODE) { Stop-Here 'Не удалось скачать изменения автора.' }

$before = git rev-parse HEAD
$new = [int](git rev-list --count HEAD..upstream/russian)
if ($new -eq 0 -and -not $Force) { Write-Host 'У автора ничего нового.'; exit 0 }
if ($new -gt 0) {
    Write-Host "Новых изменений у автора: $new"
    git log --oneline --no-decorate HEAD..upstream/russian
    git merge --no-edit upstream/russian
    if ($LASTEXITCODE) {
        git merge --abort
        Stop-Here 'Правки столкнулись, всё возвращено как было. Нужно влить руками: git merge upstream/russian'
    }
}

cargo test --workspace --locked --target-dir $target
$good = $LASTEXITCODE -eq 0
if ($good) {
    cargo build --release --locked -p smooth-shell --target-dir $target
    $good = $LASTEXITCODE -eq 0
}
if (-not $good) {
    git reset --quiet --keep $before
    Stop-Here 'Тесты или сборка не прошли, ветка возвращена как была. Установленная программа не менялась.'
}

$p = Start-Process "$target\release\smooth.exe" -ArgumentList '--install' -Wait:$false -PassThru
$null = $p.Handle  # without it the exit code is lost
if (-not $p.WaitForExit(60000) -or $p.ExitCode) { Stop-Here 'Собрано, но установить не удалось.' }
Write-Host 'Установлено.' -ForegroundColor Green

if ($new -gt 0) {
    git push --quiet origin nitdroid
    if ($LASTEXITCODE) { Stop-Here 'Ветка не отправилась на GitHub: git push origin nitdroid' }
}
