"""Делает указатели Smooth RU из набора apple_cursor: make.py <macOS-Windows.zip> <папка>

В заголовках набора записаны не те размеры: под «22» лежит картинка 32x32 с обычной стрелкой, под «32» такая же с увеличенной.
Windows верит заголовку, и стрелка выходит 16x25 точек вместо своих 12x19. Здесь все размеры делаются заново из самой большой
картинки, и в заголовке стоит то, что внутри. Указателям со значком («занят», «нельзя», «место», «человек») ставится такая же
стрелка, как обычная: в наборе она у них вдвое меньше."""
import io
import struct
import sys
import zipfile
from pathlib import Path

import numpy as np
from PIL import Image

SIZES = (32, 48, 64, 96, 128)
# На холсте 256 стрелка высотой 135, то есть 17 точек из 32. У Windows 19.
SCALE = 1.12
PLAIN = ['Pointer', 'Help', 'Cross', 'Text', 'Handwriting', 'Vert', 'Horz', 'Dng1', 'Dng2', 'Move', 'Alternate', 'Link']
BADGED = ['Unavailiable', 'Pin', 'Person']
# На холсте 32: сторона значка и его левый верхний угол. Стрелка начинается в (1, 1).
BADGE, AT = 13, (12, 15)


def largest(cur):
    """Самая большая картинка файла .cur и её горячая точка."""
    n = struct.unpack('<H', cur[4:6])[0]
    entries = [struct.unpack('<BBBBHHII', cur[6 + 16 * i : 22 + 16 * i]) for i in range(n)]
    _, _, _, _, x, y, size, at = max(entries, key=lambda e: e[0] or 256)
    return Image.open(io.BytesIO(cur[at : at + size])).convert('RGBA'), (x, y)


def shrink(im, size):
    """Уменьшает с учётом прозрачности, иначе по краям появляется грязь."""
    a = np.asarray(im, 'f4')
    a = np.dstack([a[..., :3] * a[..., 3:] / 255, a[..., 3]])
    parts = [Image.fromarray(a[..., i]).resize(size, Image.LANCZOS) for i in range(4)]
    a = np.clip(np.dstack([np.asarray(p) for p in parts]), 0, 255)
    rgb = np.where(a[..., 3:] > 0.5, a[..., :3] * 255 / np.maximum(a[..., 3:], 0.5), 0)
    return Image.fromarray(np.dstack([np.clip(rgb, 0, 255), a[..., 3]]).round().astype('u1'), 'RGBA')


def cur(pictures):
    """Файл .cur из пар «картинка, горячая точка»."""
    data = []
    for im, _ in pictures:
        b = io.BytesIO()
        im.save(b, 'png', optimize=True)
        data.append(b.getvalue())
    out, at = struct.pack('<HHH', 0, 2, len(data)), 6 + 16 * len(data)
    for (im, (x, y)), d in zip(pictures, data):
        out += struct.pack('<BBBBHHII', im.width % 256, im.height % 256, 0, 0, x, y, len(d), at)
        at += len(d)
    return out + b''.join(data)


def plain(im, hot, n):
    """Рисунок меньше, а горячая точка там же, где была."""
    side = round(n * SCALE)
    spot = [h * n / im.width for h in hot]
    corner = [round(s - h * side / im.width) for s, h in zip(spot, hot)]
    canvas = Image.new('RGBA', (n, n))
    small = shrink(im, (side, side))
    canvas.paste(small, tuple(max(c, 0) for c in corner))
    seen, whole = (np.asarray(p)[..., 3].astype('i8').sum() for p in (canvas, small))
    assert seen == whole, 'рисунок не поместился'
    return canvas, tuple(max(c, 0) + round(h * side / im.width) for c, h in zip(corner, hot))


def badge(im):
    """Круглый значок без маленькой стрелки над ним: самый широкий сплошной круг внизу рисунка."""
    a = np.asarray(im)[..., 3] > 128
    rows = np.flatnonzero(a.any(1))
    bottom = rows[-1] + 1
    width = max(np.ptp(np.flatnonzero(a[y])) + 1 for y in rows[len(rows) // 2 :])
    middle = a[bottom - width // 2]
    left = np.flatnonzero(middle)[0]
    ball = im.crop((left, bottom - width, left + width, bottom))
    y, x = np.mgrid[0:width, 0:width] + 0.5
    inside = np.clip(width / 2 - np.hypot(x - width / 2, y - width / 2), 0, 1)
    b = np.asarray(ball).copy()
    b[..., 3] = (b[..., 3] * inside).astype('u1')
    return Image.fromarray(b, 'RGBA')


def badged(arrow, ball, n):
    k = n / 32
    side = round(n * SCALE)
    canvas = Image.new('RGBA', (n, n))
    box = arrow.getbbox()
    small = shrink(arrow, (side, side))
    first = small.point(lambda v: 255 if v > 40 else 0).getchannel('A').getbbox()
    corner = (round(k) - first[0], round(k) - first[1])
    canvas.paste(small.crop((first[0], first[1], side, side)), (round(k), round(k)))
    canvas.alpha_composite(shrink(ball, (round(BADGE * k),) * 2), tuple(round(v * k) for v in AT))
    assert box and corner
    return canvas, corner


def frames(ani):
    """Кадры .ani и всё, что в файле стоит до них."""
    at, out, head = 12, [], b''
    while at + 8 <= len(ani):
        name, size = ani[at : at + 4], struct.unpack('<I', ani[at + 4 : at + 8])[0]
        if name == b'LIST' and ani[at + 8 : at + 12] == b'fram':
            i, end = at + 12, at + 8 + size
            while i + 8 <= end:
                n = struct.unpack('<I', ani[i + 4 : i + 8])[0]
                out.append(ani[i + 8 : i + 8 + n])
                i += 8 + n + n % 2
        elif name in (b'anih', b'rate', b'seq '):
            head += ani[at : at + 8 + size]
        at += 8 + size + size % 2
    return head, out


def chunk(name, data):
    return name + struct.pack('<I', len(data)) + data + b'\0' * (len(data) % 2)


def main(archive, to):
    z = zipfile.ZipFile(archive)
    read = lambda name: z.read(f'macOS-Regular-Windows/{name}')
    to.mkdir(parents=True, exist_ok=True)
    arrow, tip = largest(read('Pointer.cur'))

    def with_badge(ball, sizes):
        made = []
        for n in sizes:
            canvas, corner = badged(arrow, ball, n)
            side = round(n * SCALE)
            made.append((canvas, tuple(max(c + round(t * side / arrow.width), 0) for c, t in zip(corner, tip))))
        return cur(made)

    for name in PLAIN:
        im, hot = largest(read(f'{name}.cur'))
        (to / f'{name}.cur').write_bytes(cur([plain(im, hot, n) for n in SIZES]))
    for name in BADGED:
        (to / f'{name}.cur').write_bytes(with_badge(badge(largest(read(f'{name}.cur'))[0]), SIZES))
    head, all_frames = frames(read('Work.ani'))
    new = b''.join(chunk(b'icon', with_badge(badge(largest(f)[0]), SIZES[:3])) for f in all_frames)
    body = b'ACON' + head + chunk(b'LIST', b'fram' + new)
    (to / 'Work.ani').write_bytes(b'RIFF' + struct.pack('<I', len(body)) + body)
    # Шарик ожидания и так такой же, как круг у Windows.
    (to / 'Busy.ani').write_bytes(read('Busy.ani'))
    (to / 'LICENSE').write_bytes(z.read('LICENSE') if 'LICENSE' in z.namelist() else (to / 'LICENSE').read_bytes())


main(sys.argv[1], Path(sys.argv[2]))
