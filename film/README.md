# Ролик

Полминуты о Smooth и короткая немая петля для шапки страницы. Всё, что вы видите, нарисовано кодом:
программа рисует собственные виды (`smooth --render layers`), а `src/stage.py` кладёт их на стекло.

## Сборка

Нужны Git Bash, Python с `numpy scipy pillow moderngl soundfile playwright`, ffmpeg, Edge и видеокарта.
Сохраните музыку как `film/audio/kv-pool.mp3`, затем:

```sh
cargo build --release
sh film/build.sh
```

Результат окажется в `film/out`, а петля заодно станет `docs/images/banner.webp`. Посмотреть на часть можно за секунды:

```sh
python film/src/still.py a.png 960 2 1.0 b4.2 b17        # отдельные кадры, b4.2 — это доля 4.2
python film/src/proxy.py a.mp4 1280 6 b16 b28 film/audio/master.wav
```

## Где что лежит

- `src/film.py`: кадры от первого до последнего. Время считается в долях музыки, 129 в минуту.
- `src/stage.py`: камера, стекло, слова, свет и экспозиция. Движение использует пружины из `crates/motion`.
- `src/silk.glsl`: обои.
- `src/card.py`: приглашение в Discord для README. Знак Discord взят из [Simple Icons](https://simpleicons.org).
- `src/sound.py`: щелчки, хлопки и воздух, всё из шума и синусов. `src/music.py` монтирует музыку.
- `win/w.html`: вымышленные окна.

## Что постановочное

Виды настоящие, данные в них вымышленные. Камера, свет, цвет, который расходится кольцом, и то, как островки
выливаются из капсулы, принадлежат ролику. Окна, их владельцы и сообщения не существуют.

Надписи в самом ролике остались английскими: он сделан автором оригинала.

## Музыка

"Pool" by KV | https://www.youtube.com/c/KVmusicprod
Royalty Free Music by https://www.free-stock-music.com/kv-pool.html
Creative Commons Attribution 4.0 International (CC BY 4.0), https://creativecommons.org/licenses/by/4.0/

Сокращено: такты 7–15, 30–33 и с 70 до конца. Указание авторства должно идти всюду, куда идёт ролик.
