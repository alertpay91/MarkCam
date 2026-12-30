# Vocabulary packs (2026-12-30): fruit, vegetables, food, school, home, rooms, clothes, people,
# actions, colors and shapes, more animals and things. Writes .emoji / .svg sources into
# assets/effects, like packs.py (whose helpers it uses).
#   python -X utf8 tools/effects-art/vocab.py . ["17 Vegetables" ...]
import os
import re
import sys

ONLY = sys.argv[2:]
sys.argv = [sys.argv[0], sys.argv[1], '-']  # packs.py: helpers only, nothing written
sys.stdout, out = open(os.devnull, 'w'), sys.stdout
import packs
from packs import fl, ROOT
sys.stdout = out
packs.ONLY = ONLY
packs.written.clear()

# Fluent name -> Noto id, for what has an animated version.
MOVES = {}
for line in open(os.path.join(ROOT, 'crates/ovc-app/assets/emoji-catalog.tsv'), encoding='utf8'):
    c = line.rstrip('\r\n').split('\t')
    if 'a' in c[-1]:
        MOVES[c[1].lower()] = c[0].split('|')[0]


# Their animation starts with nothing on it (the thumbnail would be empty) or shows less.
STILL = {'burrito', 'birthday cake', 'worm', 'maple leaf', 'rainbow', 'seedling', 'running shoe', 'soft ice cream', 'tomato', 'cloud with rain', 'stop sign', 'books'}


def pics(cat, text, still=()):
    """`Name` or `Name=Fluent name`, separated by commas; animated where there is one."""
    for item in filter(None, (t.strip() for t in text.replace('\n', ' ').split(','))):
        name, _, src = item.partition('=')
        src = src or name
        noto = None if src.lower() in STILL else MOVES.get(src.lower())
        packs.save(cat, name, f'source: noto {noto}' if noto and name not in still else f'source: fluent {src}')


def grads(body):
    """fill="@a-b": a gradient from color a to b, top to bottom; "@@a-b": round; "@>a-b": left to right."""
    defs = {}

    def one(m):
        kind, a, b = m.groups()
        i = {'@': 'v', '@@': 'r', '@>': 'h'}[kind] + a + b
        stops = f'<stop offset="0" stop-color="#{a}"/><stop offset="1" stop-color="#{b}"/>'
        defs[i] = {'v': f'<linearGradient id="{i}" x1="0" y1="0" x2="0" y2="1">{stops}</linearGradient>',
                   'h': f'<linearGradient id="{i}" x1="0" y1="0" x2="1" y2="0">{stops}</linearGradient>',
                   'r': f'<radialGradient id="{i}" cx="0.36" cy="0.3" r="0.78">{stops}</radialGradient>'}[i[0]]
        return f'"url(#{i})"'
    body = re.sub(r'"(@@|@>|@)([0-9a-f]{3,6})-([0-9a-f]{3,6})"', one, body)
    return f'<defs>{"".join(defs.values())}</defs>\n{body}'


ART = {}


def draw(cat, name, body, size=(512, 512), anim=''):
    ART[name] = (size, body)
    if cat:
        packs.save(cat, name, f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size[0]} {size[1]}"{anim}>\n{grads(body)}\n</svg>')


def put(name, x, y, w):
    """A drawing from above, inside another one: `w` wide, its left top corner at x, y."""
    (sw, sh), body = ART[name]
    return f'<g transform="translate({x} {y}) scale({w / sw:.4f})">{body}</g>'


SHINE = 'fill="#fff" fill-opacity="0.45"'

# ─────────────────────────────────── Fruit ───────────────────────────────────
C = '16 Fruit'
pics(C, '''Apple=Red apple, Green apple, Banana, Orange=Tangerine, Pear, Grapes, Strawberry, Cherries, Lemon, Lime, Pineapple, Watermelon, Melon, Peach,
 Mango, Kiwi=Kiwi fruit, Coconut, Blueberries, Avocado''')
draw(C, 'Plum', f'''<path d="M262 120 Q258 70 292 36" stroke="#7a4a22" stroke-width="16" fill="none" stroke-linecap="round"/><path d="M286 82 Q360 30 420 78 Q360 128 286 82 Z" fill="@8fd45a-3c8f33"/>
<path d="M256 118 C400 78 462 190 446 296 C430 410 346 480 256 476 C160 480 80 408 66 296 C54 190 122 84 256 118 Z" fill="@@b07be8-4a1a7e"/>
<path d="M262 124 C318 200 330 340 270 470" stroke="#3a1266" stroke-opacity="0.55" stroke-width="10" fill="none" stroke-linecap="round"/><ellipse cx="160" cy="210" rx="34" ry="54" transform="rotate(24 160 210)" {SHINE}/>''')
scales = ''.join(f'<path d="M{x} {y} q{dx} {-58} {dx * 2.1:.0f} {-74} q{-dx * .2:.0f} 56 {-dx * 1.2:.0f} 92 Z" fill="@b6e36a-4fa53a"/>' for x, y, dx in
                 [(140, 210, -34), (120, 310, -38), (160, 400, -36), (372, 210, 34), (392, 310, 38), (352, 400, 36), (250, 180, -14), (262, 180, 14), (222, 300, -20), (300, 330, 20)])
draw(C, 'Dragon fruit', f'''<path d="M200 110 q-30 -60 -10 -90 q40 20 52 78 q0 -60 30 -88 q26 40 4 92 q30 -44 66 -44 q0 50 -62 84 Z" fill="@a8dc5c-4fa53a"/>
<ellipse cx="256" cy="296" rx="150" ry="190" fill="@@ff8ac0-d3156f"/>{scales}<ellipse cx="180" cy="230" rx="18" ry="44" transform="rotate(20 180 230)" {SHINE}/>''')
bumps = ''.join(f'<circle cx="{256 + 40 * c + (20 if r % 2 else 0)}" cy="{176 + 36 * r}" r="17" fill="@@ff9a9a-c22a44"/>' for r in range(8) for c in range(-4, 5)
                if (40 * c + (20 if r % 2 else 0)) ** 2 + (36 * r - 130) ** 2 < 142 ** 2)
draw(C, 'Lychee', f'''<path d="M256 150 Q250 90 280 44" stroke="#7a4a22" stroke-width="16" fill="none" stroke-linecap="round"/><path d="M274 96 Q350 40 414 84 Q352 146 274 96 Z" fill="@8fd45a-3c8f33"/>
<circle cx="256" cy="306" r="166" fill="@@f0606c-a01a34"/>{bumps}<ellipse cx="180" cy="230" rx="24" ry="40" transform="rotate(35 180 230)" {SHINE}/>''')
drupes = ''.join(f'<circle cx="{256 + 58 * c + (29 if r % 2 else 0)}" cy="{190 + 50 * r}" r="37" fill="@@ff8aa8-c8143f"/>' for r in range(6) for c in range(-3, 4)
                 if abs(58 * c + (29 if r % 2 else 0)) < [130, 150, 140, 105, 75, 40][r])
draw(C, 'Raspberry', f'''{drupes}<path d="M256 150 q-90 40 -130 -6 q60 -40 96 -30 q-24 -40 -6 -74 q46 20 46 64 q22 -40 74 -44 q0 50 -42 62 q50 0 84 44 q-70 20 -122 -16 Z" fill="@9ade62-3c8f33"/>''')
seeds = ''.join(f'<ellipse cx="{x}" cy="{y}" rx="19" ry="25" transform="rotate({a} {x} {y})" fill="@@ff8a9a-b30d2c"/>' for x, y, a in
                [(262, 280, 0), (306, 262, 30), (346, 290, 60), (268, 334, -10), (314, 316, 20), (354, 344, 40), (286, 386, -20), (332, 384, 10), (238, 372, -40), (306, 428, 0)])
draw(C, 'Pomegranate', f'''<path d="M206 118 L190 36 L236 74 L256 26 L276 74 L322 36 L306 118 Z" fill="@f0705c-a81c30"/><circle cx="256" cy="296" r="186" fill="@@ff7a6c-a3142f"/>
<path d="M300 208 C390 220 420 330 376 408 C340 462 250 460 222 396 C196 330 230 220 300 208 Z" fill="#fff1d6"/>{seeds}<ellipse cx="146" cy="226" rx="24" ry="46" transform="rotate(30 146 226)" {SHINE}/>''')

# ─────────────────────────────────── Vegetables ───────────────────────────────────
C = '17 Vegetables'
pics(C, '''Tomato, Potato, Carrot, Corn=Ear of corn, Broccoli, Lettuce=Leafy green, Cucumber, Onion, Garlic, Pepper=Bell pepper, Chili=Hot pepper,
 Eggplant, Mushroom=Brown mushroom, Peas=Pea pod, Beans, Ginger=Ginger root, Sweet potato=Roasted sweet potato, Olives=Olive''')
draw(C, 'Cabbage', f'''<path d="M256 66 C120 40 26 140 40 268 C48 400 150 470 256 468 C366 470 466 396 472 268 C484 140 392 40 256 66 Z" fill="@7fc64a-3f8f2f"/>
<path d="M60 220 C20 300 60 440 190 462 C110 400 96 300 60 220 Z M452 220 C492 300 452 440 322 462 C402 400 416 300 452 220 Z" fill="@a5dd68-4f9f38"/>
<circle cx="256" cy="262" r="166" fill="@@e6f9b8-86c850"/>
<path d="M256 98 C330 150 372 260 330 418 C300 440 230 436 190 420 C250 330 262 210 256 98 Z" fill="@d6f39c-93d05a"/>
<path d="M256 100 C300 200 296 330 252 430 M270 180 Q316 190 346 230 M284 250 Q326 262 352 306 M280 320 Q310 332 328 366 M256 180 Q210 176 168 208 M266 250 Q200 240 130 290 M268 330 Q210 320 150 360" stroke="#f7ffe4" stroke-width="9" fill="none" stroke-linecap="round"/>
<path d="M116 180 C150 120 200 104 246 104" stroke="#fff" stroke-opacity="0.5" stroke-width="14" fill="none" stroke-linecap="round"/>''')
draw(C, 'Pumpkin', f'''<path d="M240 130 Q230 70 280 34 L312 58 Q280 86 286 134 Z" fill="@7ab648-3a7a2c"/>
<ellipse cx="128" cy="300" rx="96" ry="152" fill="@@ffa53a-d9600c"/><ellipse cx="384" cy="300" rx="96" ry="152" fill="@@ff9a2e-c95406"/>
<ellipse cx="188" cy="300" rx="96" ry="170" fill="@@ffb44c-e56c0e"/><ellipse cx="324" cy="300" rx="96" ry="170" fill="@@ffae44-dc640a"/><ellipse cx="256" cy="302" rx="80" ry="178" fill="@@ffc566-f07c18"/>
<ellipse cx="226" cy="210" rx="16" ry="48" transform="rotate(10 226 210)" {SHINE}/>''')
curds = ''.join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="@@fffef4-dccfa4"/>' for x, y, r in
                [(150, 220, 62), (362, 220, 62), (204, 160, 60), (308, 160, 60), (256, 140, 56), (116, 280, 46), (396, 280, 46), (184, 280, 62), (328, 280, 62), (256, 230, 72), (256, 310, 58)])
draw(C, 'Cauliflower', f'''<path d="M256 470 C120 480 30 380 40 220 C90 240 120 280 140 330 C160 260 200 260 256 330 C312 260 352 260 372 330 C392 280 422 240 472 220 C482 380 392 480 256 470 Z" fill="@6fbf4a-2f7f30"/>{curds}
<path d="M256 474 C150 470 80 410 62 300 C130 320 190 350 256 420 C322 350 382 320 450 300 C432 410 362 470 256 474 Z" fill="@a3dc6c-4a9b38"/><path d="M256 466 V420 M200 452 Q150 400 104 344 M312 452 Q362 400 408 344" stroke="#e9fbd0" stroke-width="8" fill="none" stroke-linecap="round"/>''')
draw(C, 'Radish', f'''<path d="M250 220 C180 170 130 90 170 30 C230 60 262 140 262 220 Z" fill="@8fd45a-3c8f33"/><path d="M264 220 C260 130 300 50 370 40 C390 110 330 190 270 226 Z" fill="@7cc94c-2f8230"/>
<path d="M256 200 C360 190 410 270 380 350 C356 410 300 420 276 450 Q262 480 256 506 Q250 480 236 450 C212 420 156 410 132 350 C102 270 152 190 256 200 Z" fill="@@ff7aa0-c4103f"/>
<path d="M170 398 C200 420 226 426 240 452 Q250 480 256 506 Q262 480 272 452 C286 426 312 420 342 398 C300 410 212 410 170 398 Z" fill="#fff" fill-opacity="0.85"/><ellipse cx="186" cy="270" rx="18" ry="36" transform="rotate(24 186 270)" {SHINE}/>''')
draw(C, 'Celery', '''<path d="M150 130 C70 130 60 50 130 40 C150 0 220 10 226 50 C250 0 330 6 336 54 C400 40 440 110 380 140 C390 190 310 200 290 160 C260 200 220 196 210 160 C190 190 150 176 150 130 Z" fill="@7fce4c-2f8a34"/>
<path d="M180 140 L150 440 Q152 490 200 490 L216 140 Z" fill="@b8ec84-79bd48"/><path d="M340 140 L364 440 Q360 490 312 490 L300 140 Z" fill="@a8e070-68ad3c"/><path d="M212 130 L196 450 Q256 520 318 450 L302 130 Z" fill="@d2f6a0-8fce58"/>
<path d="M232 150 L222 450 M256 150 V470 M282 150 L292 450" stroke="#6cae3e" stroke-opacity="0.6" stroke-width="7" stroke-linecap="round"/>''')

# ─────────────────────────────────── Food and drinks ───────────────────────────────────
C = '09 Food'
pics(C, '''Rice=Cooked rice, Noodles=Steaming bowl, Soup=Pot of food, Dumplings=Dumpling, Meat=Meat on bone, Steak=Cut of meat, Chicken leg=Poultry leg,
 Bacon, Sushi, Shrimp=Fried shrimp, Butter, Honey=Honey pot, Salt, Pancakes, Waffle, Pie, Cupcake, Lollipop, Pretzel, Croissant, Bagel, Baguette=Baguette bread, Salad=Green salad, Taco, Burrito,
 Fried egg=Cooking, Moon cake, Rice ball, Peanuts, Chestnut, Pudding=Custard, Juice=Beverage box, Tea=Teacup without handle, Bubble tea, Soda=Cup with straw, Soft ice cream,
 Cereal=Bowl with spoon, Fortune cookie, Curry=Curry rice, Birthday cake''')
draw(C, 'Water', f'''<path d="M120 60 H392 L360 450 Q356 480 326 480 H186 Q156 480 152 450 Z" fill="@eaf7ff-b9dcf5" fill-opacity="0.75" stroke="#8fbfe2" stroke-width="8"/>
<path d="M134 160 Q190 136 256 160 T378 160 L354 446 Q350 468 326 468 H186 Q162 468 158 446 Z" fill="@6cc7ff-1f7fe0"/><path d="M134 160 Q190 136 256 160 T378 160 Q320 188 256 170 T134 160 Z" fill="#c4ecff"/>
<path d="M160 100 L182 420" stroke="#fff" stroke-opacity="0.65" stroke-width="16" stroke-linecap="round"/><circle cx="290" cy="300" r="12" {SHINE}/><circle cx="256" cy="380" r="9" {SHINE}/>''')
draw(C, 'Jam', f'''<rect x="110" y="140" width="292" height="330" rx="52" fill="@f0486c-8f0c34"/><rect x="110" y="140" width="292" height="60" rx="30" fill="#ffd2dc" fill-opacity="0.6"/><rect x="104" y="60" width="304" height="88" rx="24" fill="@ff8a8a-c92a3a"/>
<path d="M150 66 V142 M200 66 V142 M250 66 V142 M300 66 V142 M350 66 V142" stroke="#fff" stroke-opacity="0.35" stroke-width="16"/><rect x="146" y="226" width="220" height="180" rx="22" fill="#fff8ea"/>{fl('Strawberry', 256, 316, h=140)}<path d="M134 220 V400" stroke="#fff" stroke-opacity="0.5" stroke-width="14" stroke-linecap="round"/>''')
draw(C, 'Yogurt', f'''<path d="M110 150 H402 L366 450 Q362 476 336 476 H176 Q150 476 146 450 Z" fill="@ffffff-ccd8ea"/><path d="M121 236 H391 L376 366 H136 Z" fill="@8fc4ff-3a78da"/>{fl('Blueberries', 256, 300, h=112)}
<ellipse cx="256" cy="150" rx="152" ry="40" fill="#dfe7f2"/><ellipse cx="256" cy="144" rx="130" ry="30" fill="#fff"/><path d="M200 140 Q250 60 300 130 Q330 150 280 156 Q220 160 200 140 Z" fill="@ffffff-dfe6f2"/><path d="M330 130 L430 20" stroke="#aab6c8" stroke-width="16" stroke-linecap="round"/>''')
draw(C, 'Sausage', f'''<path d="M90 330 C70 200 190 90 330 90 C400 90 440 130 430 180 C424 220 390 230 350 226 C270 222 224 270 226 350 C226 400 190 430 150 420 C110 412 96 380 90 330 Z" fill="@@e8875a-9a3a1c"/>
<path d="M170 220 L214 256 M226 160 L260 206 M300 128 L316 180 M134 300 L188 316" stroke="#6e2410" stroke-width="13" stroke-linecap="round"/><path d="M124 300 C126 210 210 130 320 122" stroke="#fff" stroke-opacity="0.4" stroke-width="16" fill="none" stroke-linecap="round"/><path d="M430 130 l40 -20 M96 400 l-26 34" stroke="#9a3a1c" stroke-width="16" stroke-linecap="round"/>''')
draw(C, 'Potato chips', f'''<path d="M100 70 L412 70 L396 256 L412 450 L100 450 L116 256 Z" fill="@>ffd23e-f08a00"/><path d="M100 70 H412 V100 H100 Z M100 420 H412 V450 H100 Z" fill="#c92a2a"/>
<ellipse cx="256" cy="230" rx="104" ry="84" fill="#d62f3e"/><ellipse cx="226" cy="220" rx="58" ry="42" transform="rotate(-18 226 220)" fill="@@ffe99a-e0a63a"/><ellipse cx="296" cy="244" rx="56" ry="40" transform="rotate(20 296 244)" fill="@@fff0b0-e8b04a"/>
<ellipse cx="190" cy="400" rx="62" ry="40" transform="rotate(-14 190 400)" fill="@@ffeaa0-dfa038"/><ellipse cx="316" cy="410" rx="64" ry="40" transform="rotate(12 316 410)" fill="@@fff0b0-e6ac44"/><path d="M136 110 L148 250 L136 400" stroke="#fff" stroke-opacity="0.45" stroke-width="16" fill="none" stroke-linecap="round"/>''')

# ─────────────────────────────────── School things ───────────────────────────────────
C = '18 School things'
pics(C, '''Pencil, Books, Backpack, Book=Green book, Notebook, Crayon, Laptop, Ruler=Straight ruler, School, Scissors, Pen, Paintbrush, Paint=Artist palette, Paper=Page facing up, Paperclips=Linked paperclips, Pin=Pushpin,
 Clipboard, Homework=Memo, Triangle ruler=Triangular ruler, Calendar=Tear-off calendar, Microscope, Magnifying glass=Magnifying glass tilted right, Computer=Desktop computer, Keyboard, Folder=File folder, Graduation cap,
 Abacus, Test tube''')
draw(C, 'Blackboard', f'''<rect x="16" y="70" width="480" height="340" rx="20" fill="@c98d4e-7c4a20"/><rect x="42" y="96" width="428" height="288" rx="8" fill="@3f7356-1d3f2c"/>
<path d="M80 340 Q200 300 330 340 T440 320" stroke="#fff" stroke-opacity="0.08" stroke-width="30" fill="none"/><text x="256" y="214" text-anchor="middle" font-family="Segoe Print" font-size="72" fill="#f6f6f0">ABC</text><text x="256" y="310" text-anchor="middle" font-family="Segoe Print" font-size="60" fill="#ffe08a">1 2 3</text>
<rect x="30" y="404" width="452" height="24" rx="8" fill="#6b3f1a"/><rect x="330" y="388" width="78" height="20" rx="5" fill="#e8e8e8"/><rect x="110" y="394" width="50" height="12" rx="6" fill="#fff"/>''')
draw(C, 'Whiteboard', f'''<rect x="16" y="60" width="480" height="340" rx="22" fill="@d5dbe6-8a94a8"/><rect x="38" y="82" width="436" height="296" rx="8" fill="@ffffff-e8eef6"/><path d="M90 300 L170 180 L240 260 L300 150 L410 210" stroke="#2f7de0" stroke-width="13" fill="none" stroke-linecap="round" stroke-linejoin="round"/>
<circle cx="116" cy="140" r="24" fill="none" stroke="#e0364a" stroke-width="11"/><path d="M80 340 H300" stroke="#2f9e57" stroke-width="11" stroke-linecap="round"/><rect x="120" y="394" width="272" height="22" rx="8" fill="#77829a"/><rect x="150" y="380" width="80" height="16" rx="8" fill="#e0364a"/><rect x="250" y="380" width="80" height="16" rx="8" fill="#2f7de0"/>
<path d="M130 416 L90 490 M382 416 L422 490" stroke="#77829a" stroke-width="16" stroke-linecap="round"/>''')
draw(C, 'Eraser', '''<g transform="rotate(-28 256 256)"><path d="M90 200 L160 150 H440 L380 200 Z" fill="#ff9fbd"/><path d="M380 200 L440 150 V280 L380 340 Z" fill="#d9527e"/><rect x="60" y="200" width="320" height="140" rx="16" fill="@ff9cba-ee5f8c"/>
<path d="M190 200 L256 150 H440 L380 200 Z" fill="#6fb2ff"/><path d="M380 200 L440 150 V280 L380 340 Z" fill="#1f5fc4"/><path d="M190 200 H380 V340 H190 Z" fill="@4c97f5-2a68d2"/><path d="M190 236 H380 M190 304 H380" stroke="#fff" stroke-width="13"/><path d="M84 224 H170" stroke="#fff" stroke-opacity="0.6" stroke-width="13" stroke-linecap="round"/></g>
<path d="M60 440 q20 -20 40 0 q16 14 36 -4 M170 460 q20 -16 44 0" stroke="#ee7a9e" stroke-width="13" fill="none" stroke-linecap="round"/>''')
draw(C, 'Glue', '''<g transform="rotate(16 256 256)"><path d="M226 30 H286 L300 120 H212 Z" fill="@ff9a3a-e05a0a"/><path d="M190 120 H322 L352 190 H160 Z" fill="@ffb24c-ee7010"/><rect x="146" y="186" width="220" height="290" rx="34" fill="@>ffffff-cfd9ea"/><rect x="146" y="256" width="220" height="146" fill="@3f9af0-1f5fc4"/>
<text x="256" y="350" text-anchor="middle" font-family="Segoe UI" font-weight="900" font-size="64" fill="#fff">GLUE</text><path d="M172 214 V450" stroke="#fff" stroke-opacity="0.8" stroke-width="13" stroke-linecap="round"/></g>''')
draw(C, 'Pencil sharpener', '''<path d="M70 190 L130 130 H430 L380 190 Z" fill="#8ee08a"/><path d="M380 190 L430 130 V340 L380 400 Z" fill="#1f8a3c"/><rect x="70" y="190" width="310" height="210" rx="16" fill="@5fcf6a-2c9f48"/><ellipse cx="136" cy="296" rx="44" ry="50" fill="#14562a"/><ellipse cx="142" cy="296" rx="30" ry="36" fill="#0a3016"/>
<path d="M206 222 L356 252 L340 330 L196 300 Z" fill="@f2f6fb-9aa8bc"/><circle cx="272" cy="276" r="17" fill="#6b7890"/><path d="M262 276 H282" stroke="#e8eef6" stroke-width="5"/><path d="M96 440 q30 -40 64 -10 q34 26 66 -8 q-14 50 -62 46 q-46 0 -68 -28 Z" fill="@ffd98a-d9983a"/><path d="M100 440 q30 -36 60 -10 q34 26 66 -8" stroke="#e0364a" stroke-width="8" fill="none"/>''')
draw(C, 'Pencil case', f'''{fl('Pencil', 170, 170, h=230)}{fl('Straight ruler', 340, 160, h=230)}{fl('Pen', 250, 150, h=220)}<rect x="40" y="196" width="432" height="240" rx="56" fill="@8a6cf0-4a2fb4"/><path d="M60 254 H452" stroke="#ffd43b" stroke-width="16" stroke-dasharray="11 7"/><rect x="396" y="246" width="26" height="60" rx="10" fill="#ffc21c"/>
<path d="M256 300 l16 34 l37 4 l-28 25 l8 37 l-33 -19 l-33 19 l8 -37 l-28 -25 l37 -4 Z" fill="#ffd43b"/><path d="M84 224 H380" stroke="#fff" stroke-opacity="0.4" stroke-width="13" stroke-linecap="round"/>''')
keys = ''.join(f'<rect x="{136 + 64 * c}" y="{230 + 58 * r}" width="50" height="44" rx="11" fill="{"@ffb24c-ee7010" if c == 3 else "@ffffff-c8d2e2"}"/>' for r in range(4) for c in range(4))
draw(C, 'Calculator', f'''<rect x="102" y="24" width="308" height="464" rx="44" fill="@56657e-27324a"/><rect x="134" y="60" width="244" height="128" rx="18" fill="@d6f0c8-9cc88c"/><text x="362" y="156" text-anchor="end" font-family="Segoe UI" font-weight="700" font-size="84" fill="#20402a">123</text>{keys}''')
draw(C, 'Marker', '''<g transform="rotate(38 256 256)"><path d="M232 26 H280 L290 90 H222 Z" fill="#2a2a34"/><path d="M206 90 H306 V160 H206 Z" fill="@>f4f6fa-b9c3d4"/><rect x="194" y="156" width="124" height="220" rx="12" fill="@>ff6b6b-c2182c"/><rect x="194" y="220" width="124" height="80" fill="#fff"/><rect x="188" y="370" width="136" height="120" rx="24" fill="@>e63c4c-8f0c20"/><path d="M216 176 V470" stroke="#fff" stroke-opacity="0.5" stroke-width="13" stroke-linecap="round"/></g>''')
draw(C, 'Globe', f'''<path d="M150 60 A210 210 0 1 0 420 330" fill="none" stroke="@f0b24a-a8651a" stroke-width="22" stroke-linecap="round"/>{fl('Globe showing europe-africa', 268, 206, w=300)}<path d="M240 412 H290 V450 H240 Z" fill="#a8651a"/><path d="M160 494 Q160 446 264 446 Q368 446 368 494 Z" fill="@d99a3e-8a5012"/>''')
DESK = '''<path d="M60 220 H452 L480 266 H32 Z" fill="@f3bd78-d8934a"/><rect x="32" y="264" width="448" height="30" rx="6" fill="#b06e2c"/><path d="M58 294 H86 V480 H58 Z M426 294 H454 V480 H426 Z" fill="@b87632-7c4a18"/><rect x="280" y="294" width="146" height="110" fill="@d69450-a8672a"/><rect x="298" y="312" width="110" height="34" rx="5" fill="#eab26c"/><rect x="298" y="356" width="110" height="34" rx="5" fill="#eab26c"/><circle cx="353" cy="329" r="7" fill="#6b3f1a"/><circle cx="353" cy="373" r="7" fill="#6b3f1a"/>'''
draw(None, 'Empty desk', DESK)
draw(C, 'Desk', f'''{DESK}{fl('Books', 150, 180, h=110)}{fl('Red apple', 330, 200, h=70)}''')

# ─────────────────────────────────── Home ───────────────────────────────────
C = '19 Home'
pics(C, '''Bed, Sofa=Couch and lamp, Chair, Door, Window, Mirror, Shower, Bathtub, Toilet, Picture=Framed picture, Plant=Potted plant, Key, Phone=Mobile phone, Telephone, Radio, Soap, Toothbrush, Sponge, Shampoo=Lotion bottle,
 Toilet paper=Roll of paper, Broom, Bucket, Basket, Trash can=Wastebasket, Candle, Light bulb, Plate=Fork and knife with plate, Fork and knife, Knife=Kitchen knife, Spoon, Chopsticks, Pan=Shallow pan of food,
 Teapot, Cup=Hot beverage, Hammer, Ladder, Toolbox, Mailbox=Closed mailbox with raised flag, Alarm clock''')
draw(C, 'Table', '''<path d="M80 180 H432 L488 250 H24 Z" fill="@f3bd78-d8934a"/><rect x="24" y="248" width="464" height="32" rx="8" fill="#b06e2c"/><path d="M50 280 H86 L80 480 H56 Z M426 280 H462 L456 480 H432 Z" fill="@b87632-7c4a18"/><path d="M126 280 H150 L146 410 H130 Z M362 280 H386 L382 410 H366 Z" fill="#7c4a18"/><path d="M104 196 H330" stroke="#fff" stroke-opacity="0.45" stroke-width="11" stroke-linecap="round"/>''')
draw(C, 'Lamp', '''<ellipse cx="256" cy="250" rx="220" ry="60" fill="#ffe88a" fill-opacity="0.35"/><path d="M180 50 H332 L420 250 H92 Z" fill="@ffe08a-f0a020"/><ellipse cx="256" cy="250" rx="164" ry="24" fill="#fff6cc"/><path d="M206 66 L150 236" stroke="#fff" stroke-opacity="0.6" stroke-width="16" stroke-linecap="round"/><rect x="242" y="262" width="28" height="170" rx="10" fill="@>d9dfea-8a94a8"/><path d="M150 480 Q150 424 256 424 Q362 424 362 480 Z" fill="@c4ccda-78829a"/>''')
draw(C, 'Fridge', '''<rect x="110" y="16" width="292" height="470" rx="34" fill="@>f4f8fd-b4c0d4"/><path d="M110 176 H402" stroke="#8a96ac" stroke-width="9"/><rect x="136" y="90" width="18" height="66" rx="9" fill="#77829a"/><rect x="136" y="200" width="18" height="120" rx="9" fill="#77829a"/><rect x="140" y="480" width="40" height="20" rx="6" fill="#56607a"/><rect x="332" y="480" width="40" height="20" rx="6" fill="#56607a"/>
<rect x="250" y="220" width="86" height="96" rx="6" fill="#fff3b0"/><path d="M266 246 H320 M266 268 H320 M266 290 H300" stroke="#c9a53a" stroke-width="7" stroke-linecap="round"/><circle cx="293" cy="222" r="11" fill="#e0364a"/><circle cx="220" cy="80" r="15" fill="#3f9af0"/><path d="M372 50 V440" stroke="#fff" stroke-opacity="0.5" stroke-width="13" stroke-linecap="round"/>''')
draw(C, 'Oven', '''<rect x="66" y="50" width="380" height="430" rx="28" fill="@f2f5fa-aab6c8"/><rect x="66" y="50" width="380" height="92" rx="28" fill="@5c6880-343e56"/><circle cx="126" cy="96" r="21" fill="#e8eef6"/><circle cx="186" cy="96" r="21" fill="#e8eef6"/><circle cx="386" cy="96" r="21" fill="#e8eef6"/><rect x="232" y="74" width="112" height="44" rx="9" fill="#0e1a14"/><text x="288" y="108" text-anchor="middle" font-family="Segoe UI" font-weight="700" font-size="34" fill="#5ff08a">12:30</text>
<rect x="104" y="176" width="304" height="22" rx="11" fill="#77829a"/><rect x="104" y="222" width="304" height="206" rx="20" fill="@3a2418-7a3410"/><path d="M124 380 H388" stroke="#c9a27a" stroke-width="8"/><path d="M170 378 Q170 300 256 300 Q342 300 342 378 Z" fill="@f0b860-b46a1c"/><path d="M130 246 L190 246 L130 330 Z" fill="#fff" fill-opacity="0.25"/><path d="M96 50 H176 M336 50 H416" stroke="#23283a" stroke-width="16" stroke-linecap="round"/>''')
draw(C, 'Sink', '''<path d="M230 200 V110 Q230 50 290 50 Q346 50 346 104 V130" stroke="@>e8eef6-8a96ac" stroke-width="32" fill="none" stroke-linecap="round"/><path d="M168 170 V200 M150 164 H188" stroke="#8a96ac" stroke-width="20" stroke-linecap="round"/><path d="M346 150 V250" stroke="#6cc7ff" stroke-width="16" stroke-linecap="round"/>
<path d="M30 210 H482 Q486 330 380 366 H132 Q26 330 30 210 Z" fill="@ffffff-b4c4da"/><ellipse cx="256" cy="226" rx="200" ry="34" fill="#c2d2e6"/><ellipse cx="256" cy="236" rx="170" ry="22" fill="#7cc8f8"/><path d="M206 366 H306 L322 490 H190 Z" fill="@e8eef6-a4b2c8"/>''')
draw(C, 'Washing machine', '''<rect x="66" y="30" width="380" height="450" rx="32" fill="@>f8fbff-b8c4d8"/><path d="M66 128 H446" stroke="#a4b0c4" stroke-width="7"/><rect x="96" y="60" width="110" height="42" rx="9" fill="#d5deea"/><circle cx="380" cy="80" r="25" fill="#77829a"/><circle cx="312" cy="80" r="13" fill="#3fc46a"/><circle cx="256" cy="302" r="146" fill="@d2dcea-8a98b0"/><circle cx="256" cy="302" r="114" fill="@bfe6ff-2f86dc"/>
<g transform="rotate({{lin 0 360}} 256 302)"><path d="M190 280 q40 -60 84 -20 q36 30 70 6 q-6 66 -66 62 q-66 -4 -88 -48 Z" fill="#ff7a8a"/><path d="M196 330 q50 40 116 14 q-20 56 -66 48 q-40 -8 -50 -62 Z" fill="#ffd43b"/></g><path d="M180 260 Q200 214 246 206" stroke="#fff" stroke-opacity="0.75" stroke-width="16" fill="none" stroke-linecap="round"/>''', anim=' data-frames="30" data-ms="50"')
draw(C, 'Microwave', '''<rect x="16" y="106" width="480" height="300" rx="30" fill="@5c6880-2b3448"/><rect x="46" y="140" width="306" height="232" rx="18" fill="@20303c-3f5a50"/><ellipse cx="200" cy="330" rx="110" ry="18" fill="#9fc6d8" fill-opacity="0.6"/><path d="M130 270 H270 Q266 326 200 326 Q134 326 130 270 Z" fill="@ff9a5c-d0501c"/><path d="M160 256 q-14 -24 0 -44 M200 256 q-14 -24 0 -44 M240 256 q-14 -24 0 -44" stroke="#fff" stroke-opacity="0.7" stroke-width="9" fill="none" stroke-linecap="round"/>
<rect x="378" y="146" width="92" height="44" rx="8" fill="#0e1a14"/><text x="424" y="179" text-anchor="middle" font-family="Segoe UI" font-weight="700" font-size="32" fill="#5ff08a">2:00</text><circle cx="396" cy="228" r="13" fill="#d5deea"/><circle cx="452" cy="228" r="13" fill="#d5deea"/><circle cx="396" cy="270" r="13" fill="#d5deea"/><circle cx="452" cy="270" r="13" fill="#d5deea"/><rect x="380" y="306" width="88" height="42" rx="12" fill="#e0364a"/><rect x="70" y="404" width="50" height="18" rx="6" fill="#23283a"/><rect x="392" y="404" width="50" height="18" rx="6" fill="#23283a"/>''')
marks = ''.join(f'<path d="M256 82 V{112 if i % 3 == 0 else 100}" transform="rotate({i * 30} 256 256)" stroke="#33405a" stroke-width="{12 if i % 3 == 0 else 7}" stroke-linecap="round"/>' for i in range(12))
draw(C, 'Clock', f'''<circle cx="256" cy="256" r="236" fill="@4c9bf5-1a4fb0"/><circle cx="256" cy="256" r="196" fill="@ffffff-dfe8f4"/>{marks}<path d="M256 256 L172 188" stroke="#23283a" stroke-width="20" stroke-linecap="round"/><path d="M256 256 L352 178" stroke="#23283a" stroke-width="13" stroke-linecap="round"/><path d="M256 290 V110" transform="rotate({{{{lin 0 360}}}} 256 256)" stroke="#e0364a" stroke-width="6" stroke-linecap="round"/><circle cx="256" cy="256" r="17" fill="#e0364a"/>''', anim=' data-frames="60" data-ms="66"')
draw(C, 'Wardrobe', '''<rect x="70" y="20" width="372" height="446" rx="18" fill="@>d9954c-9a5a20"/><rect x="92" y="44" width="156" height="300" rx="9" fill="@f0b874-cc8840"/><rect x="264" y="44" width="156" height="300" rx="9" fill="@f0b874-cc8840"/><rect x="92" y="362" width="328" height="78" rx="9" fill="@f0b874-cc8840"/><circle cx="230" cy="200" r="11" fill="#6b3f1a"/><circle cx="282" cy="200" r="11" fill="#6b3f1a"/><rect x="216" y="394" width="80" height="14" rx="7" fill="#6b3f1a"/><path d="M96 466 H136 V496 H96 Z M376 466 H416 V496 H376 Z" fill="#7c4a18"/>''')
spines = ''.join(f'<rect x="{x}" y="{y + 100 - h}" width="{w}" height="{h}" rx="4" fill="#{c}"/><rect x="{x}" y="{y + 100 - h + 16}" width="{w}" height="8" fill="#fff" fill-opacity="0.55"/>' for y, row in
                 [(48, 'e0364a:26:84 3f9af0:30:92 ffc21c:22:76 3fae5a:32:88 8a6cf0:26:80 ff8a3a:30:94 22b8cf:24:78 e0568a:32:86 33507a:28:90'), (188, '3fae5a:32:90 ffc21c:26:80 e0364a:30:94 33507a:24:78 22b8cf:32:88 8a6cf0:28:84'), (328, '8a6cf0:28:92 ff8a3a:32:82 3f9af0:26:90 e0568a:30:78 3fae5a:24:88 e0364a:32:94 ffc21c:28:80 33507a:30:90')]
                 for x, w, h, c in [(98 + sum(int(q.split(':')[1]) + 6 for q in row.split()[:i]), int(p.split(':')[1]), int(p.split(':')[2]), p.split(':')[0]) for i, p in enumerate(row.split())])
draw(C, 'Bookshelf', f'''<rect x="66" y="20" width="380" height="450" rx="14" fill="@>c98540-8a4e1a"/><rect x="90" y="44" width="332" height="402" fill="#5e3412"/>{spines}<path d="M84 148 H428 V166 H84 Z M84 288 H428 V306 H84 Z M84 428 H428 V446 H84 Z" fill="@eab26c-b8762e"/>{fl('Potted plant', 382, 240, h=96)}''')
draw(C, 'Rug', '''<path d="M90 150 H422 L494 380 H18 Z" fill="@f0586c-a81c3c"/><path d="M112 176 H400 L454 354 H58 Z" fill="none" stroke="#ffd98a" stroke-width="13"/><path d="M256 200 L330 264 L256 334 L182 264 Z" fill="#ffd98a"/><path d="M256 228 L294 264 L256 304 L218 264 Z" fill="#2f6fd0"/><path d="M24 384 l-6 30 M70 384 l-4 30 M116 384 l-3 30 M162 384 l-2 30 M208 384 v30 M256 384 v30 M304 384 v30 M350 384 l2 30 M396 384 l3 30 M442 384 l4 30 M488 384 l6 30" stroke="#ffe7b8" stroke-width="11" stroke-linecap="round"/>''')
draw(C, 'Pillow', '''<path d="M70 120 Q256 170 442 120 Q470 116 466 146 Q430 256 466 366 Q470 396 442 392 Q256 342 70 392 Q42 396 46 366 Q82 256 46 146 Q42 116 70 120 Z" fill="@@f2f8ff-8fb4ea"/><path d="M110 170 Q250 200 390 170" stroke="#fff" stroke-width="16" stroke-opacity="0.8" fill="none" stroke-linecap="round"/><path d="M400 180 Q390 220 396 256 M112 330 Q122 300 116 256" stroke="#5f8ace" stroke-opacity="0.6" stroke-width="10" fill="none" stroke-linecap="round"/>''')
draw(C, 'Towel', '''<rect x="40" y="70" width="432" height="26" rx="13" fill="@e8eef6-8a96ac"/><path d="M130 64 H382 V430 H130 Z" fill="@>5fd0c0-1f8f86"/><path d="M130 340 H382 V366 H130 Z M130 380 H382 V394 H130 Z" fill="#e4fff8"/><path d="M130 430 H382 V448 H130 Z" fill="#177068"/><path d="M160 90 V320" stroke="#fff" stroke-opacity="0.45" stroke-width="14" stroke-linecap="round"/>''')
draw(C, 'Toothpaste', '''<g transform="rotate(-24 256 256)"><path d="M120 170 L400 150 Q420 256 400 362 L120 342 Z" fill="@ffffff-c4d2e6"/><path d="M400 146 H436 V366 H400 Z" fill="#b4c2d8"/><path d="M150 214 L390 200 V312 L150 298 Z" fill="@3fc4e8-1f7fd0"/><text x="270" y="278" text-anchor="middle" font-family="Segoe UI" font-weight="900" font-size="58" fill="#fff">MINT</text><rect x="84" y="196" width="40" height="120" rx="10" fill="@e0364a-9a1428"/><path d="M84 256 Q50 230 40 262 Q20 290 50 296 Q76 296 84 276 Z" fill="#c4f2ff"/></g>''')

# ─────────────────────────────────── Clothes ───────────────────────────────────
C = '20 Clothes'
pics(C, '''T-shirt, Pants=Jeans, Shorts, Dress, Coat, Socks, Sneakers=Running shoe, Shoes=Mans shoe, Boots=Womans boot, Hiking boot, Sandals=Womans sandal, Flip-flop=Thong sandal, High heels=High-heeled shoe, Gloves, Scarf,
 Hat=Womans hat, Top hat, Cap=Billed cap, Glasses, Sunglasses, Watch, Ring, Tie=Necktie, Crown, Swimsuit=One-piece swimsuit, Blouse=Womans clothes, Handbag, Purse, Umbrella''')
draw(C, 'Skirt', '''<path d="M160 70 H352 L460 420 Q256 480 52 420 Z" fill="@ff8ab8-c9246c"/><path d="M160 70 H352 L362 110 H150 Z" fill="#9a1450"/><path d="M196 110 L140 438 M256 110 V452 M316 110 L372 438" stroke="#9a1450" stroke-opacity="0.45" stroke-width="10" stroke-linecap="round"/><path d="M62 392 Q256 450 450 392" stroke="#fff" stroke-opacity="0.75" stroke-width="13" fill="none"/>''')
draw(C, 'Sweater', '''<path d="M176 80 Q256 130 336 80 L420 118 Q470 150 490 390 L410 404 L386 250 V450 H126 V250 L102 404 L22 390 Q42 150 92 118 Z" fill="@f05c5c-a81c34"/><path d="M176 80 Q256 150 336 80 L326 66 Q256 110 186 66 Z" fill="#7e1026"/><path d="M126 424 H386 V456 H126 Z M22 374 L104 388 L100 414 L18 398 Z M490 374 L408 388 L412 414 L494 398 Z" fill="#7e1026"/>
<path d="M128 250 l32 -30 l32 30 l32 -30 l32 30 l32 -30 l32 30 l32 -30 l32 30" stroke="#fff" stroke-width="13" fill="none" stroke-linejoin="round"/><path d="M130 310 H382" stroke="#ffd43b" stroke-width="13" stroke-dasharray="20 16"/>''')
draw(C, 'Jacket', '''<path d="M180 60 L256 110 L332 60 L424 104 Q474 150 490 400 L412 410 L390 250 V460 H122 V250 L100 410 L22 400 Q38 150 88 104 Z" fill="@4c86d8-1e3f86"/><path d="M180 60 L256 110 L332 60 L350 110 L282 170 L256 120 L230 170 L162 110 Z" fill="#17306a"/><path d="M256 122 V460" stroke="#ffd98a" stroke-width="13" stroke-dasharray="10 6"/><path d="M150 330 H226 V400 H150 Z M286 330 H362 V400 H286 Z" fill="#2a57a8" stroke="#17306a" stroke-width="7"/><path d="M122 436 H390 V462 H122 Z" fill="#17306a"/><path d="M110 140 Q80 200 70 330" stroke="#fff" stroke-opacity="0.35" stroke-width="14" fill="none" stroke-linecap="round"/>''')
stars = ''.join(f'<circle cx="{x}" cy="{y}" r="11" fill="#ffe08a"/>' for x, y in [(176, 130), (330, 130), (190, 200), (320, 210), (100, 160), (410, 160), (190, 340), (310, 350), (180, 420), (326, 430)])
draw(C, 'Pajamas', f'''<path d="M190 40 L256 80 L322 40 L400 70 Q440 100 456 230 L390 242 L374 170 V262 H138 V170 L122 242 L56 230 Q72 100 112 70 Z" fill="@8fb4ff-4a6fd8"/><path d="M190 40 L256 100 L322 40 L306 32 L256 66 L206 32 Z" fill="#fff"/><path d="M256 100 V262" stroke="#3452b0" stroke-width="7"/><circle cx="256" cy="140" r="8" fill="#fff"/><circle cx="256" cy="190" r="8" fill="#fff"/><circle cx="256" cy="238" r="8" fill="#fff"/>
<path d="M142 280 H370 L386 486 H282 L256 350 L230 486 H126 Z" fill="@8fb4ff-4a6fd8"/><path d="M142 280 H370 L372 304 H140 Z" fill="#3452b0"/>{stars}''')
draw(C, 'Belt', '''<path d="M20 206 H492 V306 H20 Z" fill="@a8622a-5e2f10"/><path d="M20 224 H492 M20 288 H492" stroke="#e0a868" stroke-width="5" stroke-dasharray="14 10"/><rect x="170" y="176" width="150" height="160" rx="24" fill="none" stroke="@ffe08a-c98a14" stroke-width="28"/><path d="M180 256 H290" stroke="#ffd35a" stroke-width="18" stroke-linecap="round"/><circle cx="370" cy="256" r="10" fill="#2f1606"/><circle cx="410" cy="256" r="10" fill="#2f1606"/><circle cx="450" cy="256" r="10" fill="#2f1606"/>''')

# ─────────────────────────────────── People ───────────────────────────────────
pics('21 Family and jobs', '''Mother=Woman, Father=Man beard, Sister=Girl, Brother=Boy, Baby, Grandma=Old woman, Grandpa=Old man, Uncle=Man, Aunt=Woman curly hair, Hug=People hugging,
 Doctor=Man health worker, Nurse=Woman health worker, Teacher=Woman teacher, Police officer, Firefighter, Farmer, Cook, Pilot, Artist, Scientist, Singer, Astronaut, Builder=Construction worker, Mechanic, Student,
 Judge, Office worker, Detective, King=Person with crown, Prince, Princess, Superhero=Man superhero, Fairy=Woman fairy, Wizard=Man mage, Mermaid=Woman merpeople, Ninja''', still=('Hug',))

# ─────────────────────────────────── Actions ───────────────────────────────────
C = '22 Actions'
pics(C, '''Run=Person running, Walk=Person walking, Swim=Person swimming, Dance=Woman dancing, Climb=Person climbing, Ride a bike=Person biking, Surf=Person surfing, Ski=Skier, Row a boat=Person rowing boat, Bounce a ball=Person bouncing ball,
 Juggle=Person juggling, Lift weights=Person lifting weights, Do a cartwheel=Person cartwheeling, Meditate=Person in lotus position, Sleep=Person in bed, Take a bath=Person taking bath, Raise your hand=Person raising hand, Play golf=Person golfing,
 Wrestle=Person wrestling, Write=Writing hand, Sing=Singer, Paint a picture=Artist, Cook dinner=Cook, Use a computer=Technologist, Shrug=Person shrugging, Take a selfie=Selfie, Get a haircut=Person getting haircut, Play water polo=Person playing water polo''', still=('Write', 'Dance', 'Take a selfie'))
draw(C, 'Brush your teeth', f'''{fl('Beaming face with smiling eyes', 226, 256, w=400)}<g transform="translate({{{{osc2 -26 34}}}} 0)">{fl('Toothbrush', 330, 330, w=260)}</g><circle cx="190" cy="350" r="17" fill="#fff"/><circle cx="222" cy="368" r="22" fill="#eafaff"/><circle cx="260" cy="356" r="15" fill="#fff"/>''', anim=' data-frames="20" data-ms="50"')
draw(C, 'Read a book', f'''{fl('Child', 256, 190, h=330)}{fl('Open book', 256, 390, w=330)}''')
draw(C, 'Eat', f'''{fl('Face savoring food', 230, 240, w=390)}<g transform="translate({{{{osc 40 -20}}}} {{{{osc 30 -10}}}})">{fl('Hamburger', 390, 380, w=190)}</g>''', anim=' data-frames="14" data-ms="85"')
draw(C, 'Drink', f'''{fl('Smiling face with smiling eyes', 230, 240, w=390)}<g transform="translate({{{{osc 24 -16}}}} 0)">{fl('Cup with straw', 390, 340, h=250)}</g>''', anim=' data-frames="14" data-ms="85"')
draw(C, 'Wake up', f'''{fl('Yawning face', 220, 280, w=360)}<g transform="rotate({{{{osc2 -14 14}}}} 400 130)">{fl('Alarm clock', 400, 130, w=190)}</g>''', anim=' data-frames="16" data-ms="50"')
draw(C, 'Wash your hands', f'''{fl('Palms up together', 256, 350, w=340)}{fl('Soap', 256, 190, w=200)}<g transform="translate(0 {{{{lin 0 -90}}}})" opacity="{{{{osc 0.2 1}}}}"><circle cx="150" cy="180" r="24" fill="#c4ecff"/><circle cx="370" cy="150" r="30" fill="#d6f3ff"/><circle cx="330" cy="230" r="17" fill="#c4ecff"/></g>''', anim=' data-frames="24" data-ms="60"')
draw(C, 'Listen to music', f'''{fl('Smiling face with smiling eyes', 256, 310, w=310)}{fl('Headphone', 256, 270, w=390)}<g transform="translate(0 {{{{osc 0 -24}}}})">{fl('Musical note', 52, 96, h=100)}{fl('Musical notes', 450, 90, h=100)}</g>''', anim=' data-frames="14" data-ms="85"')
draw(C, 'Watch TV', f'''{fl('Television', 256, 172, h=310)}{fl('Child', 130, 410, h=190)}{fl('Popcorn', 390, 420, h=160)}''')

# ─────────────────────────────────── Colors and shapes ───────────────────────────────────
C = '23 Colors and shapes'
SPLAT = 'M256 40 C300 30 316 84 356 84 C410 74 450 110 430 160 C420 196 486 210 480 262 C474 312 420 300 414 340 C420 400 386 440 340 420 C306 404 300 474 252 474 C204 474 206 412 170 414 C116 428 76 396 90 344 C100 304 34 300 32 250 C32 200 92 206 96 170 C82 110 122 72 172 88 C214 96 214 46 256 40 Z'
for n, a, b in [('Red', 'ff6b6b', 'c8102e'), ('Orange color', 'ffb04c', 'ee6a00'), ('Yellow', 'fff07a', 'f5b800'), ('Green', '7fe07a', '1f8f3c'), ('Blue', '6cb8ff', '1650d0'), ('Purple', 'c08af8', '6a1fb8'), ('Pink', 'ffb4d6', 'f0489a'),
                ('Brown', 'c08850', '6a3a14'), ('Black', '5a5a66', '0c0c12'), ('White', 'ffffff', 'd4dce8'), ('Gray', 'c4cad4', '747c8c'), ('Gold', 'fff0a8', 'c98a0c')]:
    draw(C, n, f'<path d="{SPLAT}" fill="@@{a}-{b}"/><path d="M130 180 Q160 130 214 134" stroke="#fff" stroke-opacity="0.7" stroke-width="22" fill="none" stroke-linecap="round"/><circle cx="446" cy="420" r="26" fill="@@{a}-{b}"/><circle cx="60" cy="430" r="19" fill="@@{a}-{b}"/>')
for n, p, a, b in [('Circle', '<circle cx="256" cy="256" r="210" {}/>', 'ff8a8a', 'd0203c'), ('Square', '<rect x="60" y="60" width="392" height="392" rx="26" {}/>', '7cc0ff', '1c5cd0'), ('Triangle', '<path d="M256 56 L470 438 H42 Z" stroke-linejoin="round" {}/>', '8fe08a', '1f8f44'),
                   ('Rectangle', '<rect x="26" y="126" width="460" height="260" rx="26" {}/>', 'ffc46a', 'ec7410'), ('Oval', '<ellipse cx="256" cy="256" rx="230" ry="150" {}/>', 'c79bff', '6c28c8'), ('Diamond', '<path d="M256 30 L440 256 L256 482 L72 256 Z" stroke-linejoin="round" {}/>', '7cecf4', '0c8fae'),
                   ('Star shape', '<path d="M256 34 L322 182 L482 198 L362 306 L398 464 L256 380 L114 464 L150 306 L30 198 L190 182 Z" stroke-linejoin="round" {}/>', 'fff07a', 'f0a400'), ('Heart shape', '<path d="M256 460 C90 340 40 260 44 180 C50 90 170 50 256 150 C342 50 462 90 468 180 C472 260 422 340 256 460 Z" stroke-linejoin="round" {}/>', 'ff9ac4', 'e0246c'),
                   ('Pentagon', '<path d="M256 40 L474 200 L390 456 H122 L38 200 Z" stroke-linejoin="round" {}/>', 'a8e86a', '4c9f1c'), ('Hexagon', '<path d="M146 66 H366 L476 256 L366 446 H146 L36 256 Z" stroke-linejoin="round" {}/>', 'ffa88a', 'd8441c')]:
    draw(C, n, p.format(f'fill="@{a}-{b}" stroke="#fff" stroke-width="16"'))

# ─────────────────────────────────── More animals and things ───────────────────────────────────
pics('07 Animals', '''Ant, Ladybug=Lady beetle, Worm, Wolf, Fox, Bear, Panda, Tiger, Deer, Koala, Swan, Turkey, Goose, Donkey, Leopard, Polar bear, Otter, Seal, Lobster, Jellyfish, Squid, Shrimp (animal)=Shrimp, Mosquito, Lizard, Llama, Fly, Beaver, Rhino=Rhinoceros, Unicorn''')
C = '11 Things and places'
pics(C, '''Motorcycle, Truck=Delivery truck, Taxi, Boat=Sailboat, Van=Minibus, Scooter=Kick scooter, Skateboard, Tram, Subway=Metro, Speedboat, Canoe, Traffic light=Vertical traffic light, Stop sign,
 Castle, Factory, Church, Bank, Hotel, Shop=Convenience store, Post office, Museum=Classical building, Cinema, Stadium, Island=Desert island, Desert, Bridge=Bridge at night, City=Cityscape, Tent, Playground=Playground slide, Fountain,
 Rainbow, Cloud, Rain cloud=Cloud with rain, Lightning=High voltage, Snowflake, Tornado, Planet=Ringed planet, Comet, Fire, Leaf=Maple leaf, Cactus, Seedling, Rock, Wood, Palm tree, Water wave,
 Robot, Puzzle=Puzzle piece, Video game, Piano=Musical keyboard, Microphone, Headphones=Headphone, Volleyball, Table tennis=Ping pong, Badminton, Present=Wrapped gift, Treasure=Gem stone, Coin, Money=Money bag, Sword=Dagger, Shield, Map=World map, Compass,
 Telescope, Magnet, Suitcase=Luggage, Shopping cart, Pumpkin lantern=Jack-o-lantern, Thermometer, Medicine=Pill, Bandage=Adhesive bandage, Stethoscope''', still=('Robot',))

# ─────────────────────────────────── Rooms ───────────────────────────────────
C = '24 Rooms'
W, H = 900, 620
FL = {n: f for n, f in ART.items()}


def room(name, wall, floor, body, extra=''):
    draw(C, name, f'''<clipPath id="room"><rect x="14" y="14" width="872" height="592" rx="44"/></clipPath><g clip-path="url(#room)"><rect width="900" height="430" fill="@{wall}"/><path d="M0 420 H900 V620 H0 Z" fill="@{floor}"/><path d="M0 414 H900 V430 H0 Z" fill="#fff" fill-opacity="0.75"/>{body}</g>
<rect x="14" y="14" width="872" height="592" rx="44" fill="none" stroke="#fff" stroke-width="16"/>''', (W, H))


def win(x, y, w=190, h=160):
    return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="12" fill="@9adcff-e2f6ff" stroke="#fff" stroke-width="13"/><circle cx="{x + w * .72}" cy="{y + h * .34}" r="{h * .13}" fill="#ffd43b"/><path d="M{x + w / 2} {y} V{y + h} M{x} {y + h / 2} H{x + w}" stroke="#fff" stroke-width="9"/>'


TILES = '<path d="' + ' '.join(f'M0 {y} H900' for y in range(60, 420, 60)) + ' ' + ' '.join(f'M{x} 0 V420' for x in range(60, 900, 60)) + '" stroke="#fff" stroke-opacity="0.45" stroke-width="4"/>'
counter = '<rect x="300" y="300" width="330" height="24" rx="6" fill="#6b4a34"/><rect x="306" y="322" width="318" height="190" fill="@fff4e0-e0c49a"/><path d="M412 322 V512 M518 322 V512" stroke="#b8946a" stroke-width="6"/><circle cx="398" cy="410" r="8" fill="#8a6a44"/><circle cx="426" cy="410" r="8" fill="#8a6a44"/><circle cx="532" cy="410" r="8" fill="#8a6a44"/>'
room('Kitchen', 'ffe9b8-ffd68a', 'd99a5c-a8672e', win(360, 70) + counter + put('Fridge', -20, 140, 390) + put('Oven', 612, 286, 236) + fl('Pot of food', 690, 256, h=90) + fl('Red apple', 350, 272, h=54) + fl('Teapot', 440, 264, h=74) + fl('Banana', 560, 270, h=56) + '<rect x="620" y="70" width="230" height="110" rx="10" fill="@d9954c-a8672e"/><path d="M735 70 V180" stroke="#7c4a18" stroke-width="6"/><circle cx="718" cy="128" r="7" fill="#fff"/><circle cx="752" cy="128" r="7" fill="#fff"/>')
room('Bathroom', 'a8e4f2-7cc8e0', 'e4eef6-b4c8da', TILES + fl('Bathtub', 250, 400, w=370) + put('Sink', 480, 300, 200) + fl('Mirror', 580, 170, h=200) + fl('Toilet', 768, 420, h=240) + put('Towel', 700, 70, 150) + fl('Soap', 520, 320, h=44) + fl('Toothbrush', 640, 316, h=54) + fl('Duck', 200, 300, h=70) + '<ellipse cx="420" cy="560" rx="150" ry="24" fill="#5fb4e8" fill-opacity="0.7"/>')
room('Bedroom', 'd6c4ff-b49cf0', 'c98d54-8f5a28', win(110, 70) + put('Rug', 240, 380, 330) + put('Wardrobe', 535, 110, 380) + '<rect x="26" y="400" width="96" height="104" rx="8" fill="@d9954c-8a4e1a"/><circle cx="74" cy="440" r="6" fill="#5e3412"/>' + put('Lamp', 10, 275, 130) + fl('Bed', 330, 390, w=420) + fl('Teddy bear', 590, 510, h=110) + fl('Framed picture', 450, 140, h=120))
room('Living room', 'ffd9c0-f8b48c', 'd9a066-a06a34', win(80, 60) + put('Rug', 190, 400, 380) + '<path d="M90 300 Q90 250 140 250 H410 Q460 250 460 300 V400 H90 Z" fill="@e8586c-b02844"/><rect x="60" y="350" width="60" height="150" rx="26" fill="#a02240"/><rect x="430" y="350" width="60" height="150" rx="26" fill="#a02240"/><rect x="104" y="390" width="342" height="70" rx="20" fill="@f47a8a-c83a54"/><path d="M275 392 V458" stroke="#a02240" stroke-width="6"/>' + put('Pillow', 130, 330, 100) + '<rect x="560" y="390" width="290" height="80" rx="10" fill="@a8672a-6e3f14"/>' + fl('Television', 705, 290, h=210) + fl('Potted plant', 520, 340, h=170) + fl('Framed picture', 400, 130, h=120))
room('Dining room', 'c8ecc0-94cf94', 'c98d54-8f5a28', win(350, 50) + fl('Chair', 150, 380, h=300) + f'<g transform="translate(900 0) scale(-1 1)">{fl("Chair", 150, 380, h=300)}</g>' + put('Table', 210, 230, 480) + fl('Fork and knife with plate', 360, 400, w=110) + fl('Fork and knife with plate', 540, 400, w=110) + fl('Pot of food', 450, 370, h=100) + fl('Bouquet', 740, 150, h=130) + fl('Framed picture', 180, 140, h=120))
room('Garden', '8fd8ff-d8f4ff', '86d45c-3f9a34', fl('Sun', 760, 110, h=150) + fl('Cloud', 220, 110, h=100) + fl('House with garden', 210, 330, h=300) + fl('Deciduous tree', 720, 330, h=310) + '<path d="M380 340 H620 M380 380 H620" stroke="#fff" stroke-width="13"/><path d="M400 310 V430 M450 310 V430 M500 310 V430 M550 310 V430 M600 310 V430" stroke="#fff" stroke-width="18" stroke-linecap="round"/>' + fl('Tulip', 420, 510, h=120) + fl('Sunflower', 520, 500, h=140) + fl('Rose', 620, 520, h=120) + fl('Butterfly', 480, 210, h=80) + fl('Bucket', 320, 530, h=100))
room('Garage', 'd2d9e4-a4b0c2', 'a0a8b4-6c7482', '<rect x="60" y="60" width="440" height="330" rx="10" fill="@f4f7fb-c4cedc"/><path d="M60 126 H500 M60 192 H500 M60 258 H500 M60 324 H500" stroke="#98a4b8" stroke-width="7"/>' + fl('Automobile', 300, 440, w=430) + fl('Bicycle', 700, 450, w=280) + '<rect x="560" y="250" width="290" height="18" rx="5" fill="#8a5a2a"/>' + fl('Toolbox', 640, 200, h=100) + fl('Hammer', 740, 130, h=100) + fl('Wrench', 820, 130, h=100) + fl('Bucket', 780, 210, h=80) + fl('Ladder', 540, 160, h=170))
room('Classroom', 'fff0c4-ffdf94', 'd9a066-a06a34', put('Blackboard', 210, 10, 400) + put('Clock', 640, 50, 110) + fl('World map', 780, 220, w=170) + put('Bookshelf', -10, 170, 280) + put('Desk', 230, 330, 230) + put('Desk', 480, 330, 230) + fl('Backpack', 780, 500, h=140) + put('Globe', 720, 300, 120))
room('Library', 'e0c8a4-c49c6c', '9a5a2a-6e3a14', put('Bookshelf', 20, 40, 400) + put('Bookshelf', 480, 40, 400) + '<rect x="230" y="420" width="440" height="26" rx="8" fill="#c98540"/><path d="M260 446 V590 M640 446 V590" stroke="#8a4e1a" stroke-width="22"/>' + fl('Open book', 380, 390, w=150) + fl('Books', 560, 370, h=110) + put('Lamp', 420, 270, 110))
room('Office', 'c4dcf4-94b8e0', 'b4bcc8-808a9a', win(80, 60, 250, 190) + put('Bookshelf', 610, 110, 330) + put('Empty desk', 200, 200, 420) + fl('Desktop computer', 410, 310, h=170) + fl('Telephone', 555, 370, h=64) + fl('Hot beverage', 270, 372, h=60) + fl('Chair', 120, 470, h=230) + fl('Potted plant', 800, 500, h=150))
mini = [('Bedroom', 60, 190), ('Bathroom', 460, 190), ('Kitchen', 60, 446), ('Living room', 460, 446)]
draw(C, 'House (inside)', '<path d="M450 10 L888 186 H12 Z" fill="@f0586c-a81c3c" stroke="#7e1026" stroke-width="10" stroke-linejoin="round"/><rect x="40" y="176" width="820" height="552" fill="@fff4e0-e0c49a"/>' +
     ''.join(put(n, x, y, 380).replace('id="room"', f'id="r{i}"').replace('url(#room)', f'url(#r{i})') for i, (n, x, y) in enumerate(mini)), (900, 740))

# ─────────────────────────────────── Fun with food on the face ───────────────────────────────────
C = '13 Face fun'
F = packs.face
packs.save(C, 'Carrot nose', F('-0.6 -0.3 1.2 2.0', f'  <g transform="rotate(-42 0 0.55)">{fl("Carrot", 0, 0.75, w=1.1)}</g>'))
packs.save(C, 'Pineapple hat', F('-1.6 -4.9 3.2 3.6', '  ' + fl('Pineapple', 0, -3.0, h=3.3)))
packs.save(C, 'Watermelon smile', F('-1.4 0.6 2.8 1.6', """  <defs><linearGradient id="w" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff7a86"/><stop offset="1" stop-color="#e0263e"/></linearGradient></defs>
  <path d="M-1.25 0.8 H1.25 A1.25 1.25 0 0 1 -1.25 0.8 Z" fill="#2f8f3a"/><path d="M-1.14 0.8 H1.14 A1.14 1.14 0 0 1 -1.14 0.8 Z" fill="#eaffd0"/><path d="M-1.02 0.8 H1.02 A1.02 1.02 0 0 1 -1.02 0.8 Z" fill="url(#w)"/>
  """ + ''.join(f'<ellipse cx="{x}" cy="{y}" rx="0.05" ry="0.085" fill="#2a1016"/>' for x, y in [(-0.7, 1.0), (-0.35, 1.05), (0, 1.0), (0.35, 1.05), (0.7, 1.0), (-0.45, 1.34), (-0.12, 1.4), (0.2, 1.36), (0.5, 1.3), (0, 1.66)])))
packs.save(C, 'Banana smile', F('-1.5 0.4 3.0 1.7', """  <defs><linearGradient id="b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff07a"/><stop offset="1" stop-color="#f0a800"/></linearGradient></defs>
  <path d="M-1.25 0.62 Q0 1.62 1.25 0.62 L1.36 0.74 Q0.9 1.98 0 1.98 Q-0.9 1.98 -1.36 0.74 Z" fill="url(#b)" stroke="#c98400" stroke-width="0.03" stroke-linejoin="round"/><path d="M-1.38 0.56 L-1.2 0.56 L-1.18 0.72 L-1.36 0.78 Z M1.38 0.56 L1.2 0.56 L1.18 0.72 L1.36 0.78 Z" fill="#5e3a10"/>
  <path d="M-1.1 1.0 Q0 1.94 1.1 1.0" stroke="#d99a00" stroke-width="0.035" fill="none"/>"""))
packs.save(C, 'Tomato nose', F('-0.8 -0.4 1.6 1.6', '  ' + fl('Tomato', 0, 0.42, w=1.1)))
packs.save(C, 'Cucumber eyes', F('-1.3 -0.6 2.6 1.2', ''.join(f'<circle cx="{x}" cy="0" r="0.48" fill="#3f8f34"/><circle cx="{x}" cy="0" r="0.42" fill="#d8f5b0"/><circle cx="{x}" cy="0" r="0.24" fill="#bfe88a"/>' + ''.join(f'<ellipse cx="{x + 0.15 * c:.3f}" cy="{0.15 * s:.3f}" rx="0.035" ry="0.055" fill="#f8ffe4"/>' for c, s in [(1, 0), (0.5, 0.87), (-0.5, 0.87), (-1, 0), (-0.5, -0.87), (0.5, -0.87)]) for x in (-0.62, 0.62))))

print(len(packs.written), 'files')
