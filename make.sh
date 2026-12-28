set -ex
sw_vers
mkdir -p src/"Проект/Папка с пробелом" src/"Проект/пустая" out
printf 'Привет, образ\n' > src/"Проект/отчёт за май.txt"
python3 -c "open('src/Проект/длинный.txt','w').write('строка текста, которая хорошо жмётся\n'*40000)"
python3 -c "
import hashlib
b=b''; i=0
while len(b)<70000: b+=hashlib.sha256(str(i).encode()).digest(); i+=1
open('src/Проект/Папка с пробелом/случайное.bin','wb').write(b)"
: > src/"Проект/пустой.dat"
ln -s /Applications src/Applications
ln src/"Проект/отчёт за май.txt" src/"Проект/вторая ссылка.txt"
(cd src && find . -type f -print0 | sort -z | xargs -0 shasum -a 256) > out/sums.txt
mk() { hdiutil create -quiet -ov -volname "Образ" -srcfolder src "$@"; }
mk -fs HFS+ -format UDZO out/hfs-zlib.dmg
mk -fs HFS+ -format UDBZ out/hfs-bzip.dmg
mk -fs HFS+ -format UDCO out/hfs-adc.dmg || true
mk -fs HFS+ -format UDZO -layout SPUD out/hfs-apm.dmg
mk -fs HFS+ -format UDZO -layout NONE out/hfs-none.dmg
mk -fs APFS -format ULFO out/apfs-lzfse.dmg
mk -fs APFS -format ULMO out/apfs-lzma.dmg
mk -fs "Case-sensitive APFS" -format UDZO out/apfs-case.dmg || true
printf secret | hdiutil create -quiet -ov -volname "Образ" -srcfolder src -fs HFS+ -format UDZO -encryption AES-256 -stdinpass out/locked.dmg
# Файлы, сжатые самой macOS, и разорванный на куски файл: читаются иначе, чем обычные.
for fs in HFS+ APFS; do
  n=$(echo $fs | tr -d + | tr A-Z a-z)
  hdiutil create -quiet -ov -size 24m -fs $fs -volname Odd rw-$n.dmg
  m=$(hdiutil attach rw-$n.dmg | awk -F'\t' '/Volumes/{print $3}')
  ditto --hfsCompression src/"Проект" "$m/сжатое"
  mkdir "$m/мелочь"; for i in $(seq 1 1200); do head -c 5000 /dev/zero | tr '\0' 'a' > "$m/мелочь/$i"; done; sync
  for i in $(seq 1 2 1200); do rm "$m/мелочь/$i"; done; sync
  python3 - "$m" <<'P'
import hashlib,sys
b=b''; i=0
while len(b)<4000000: b+=hashlib.sha256(b'x%d'%i).digest(); i+=1
f=open(sys.argv[1]+'/куски.bin','wb')
for k in range(0,len(b),4096): f.write(b[k:k+4096]); f.flush()
f.close()
P
  rm -rf "$m/мелочь"; printf 'fork' > "$m/вилка.txt"; printf 'resource' > "$m/вилка.txt/..namedfork/rsrc"
  ls -lO "$m/сжатое"; (cd "$m" && find . -type f -not -path './.*' -print0 | sort -z | xargs -0 shasum -a 256) > out/sums-odd-$n.txt
  hdiutil detach "$m"
  hdiutil convert -quiet rw-$n.dmg -format UDZO -o out/odd-$n.dmg
done
ls -la out; cat out/sums*.txt
