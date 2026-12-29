"""The effects and backgrounds with the teacher's own name ("With your name").
    python tools/effects-art/named.py [part of a name …]
Renders assets/named with Edge: pictures WITHOUT the name, each with a <picture>.name.json
that says where MarkCam writes it (crates/ovc-app/src/nametag.rs). The results are committed;
the installer scripts copy them."""
import base64, json, io, os, sys, time, subprocess, math, random
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from PIL import Image
ROOT = Path(__file__).resolve().parents[2]; OUT = ROOT/'assets/named'; TMP = ROOT/'assets/cache/named'
EFF, BG = 'effects/00 With your name/', 'backgrounds/'
PACK = ROOT/'assets/out/effects'
FONTS = ROOT/'crates/ovc-app/assets/fonts'
EDGE = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'

def art(rel, frame=0):
    i = Image.open(PACK / rel); i.seek(min(frame, getattr(i, 'n_frames', 1) - 1))
    b = io.BytesIO(); i.convert('RGBA').save(b, 'PNG')
    return 'data:image/png;base64,' + base64.b64encode(b.getvalue()).decode()
def img(rel, x, y, w, rot=0, frame=0, extra=''):
    return f'<img src="{art(rel, frame)}" style="position:absolute;left:{x}px;top:{y}px;width:{w}px;transform:rotate({rot}deg);filter:drop-shadow(0 6px 6px #0004);{extra}">'
CSS = f"""@font-face{{font-family:Lilita;src:url('{(FONTS/'LilitaOne-Regular.ttf').as_uri()}')}}
@font-face{{font-family:Pop;src:url('{(FONTS/'Poppins-ExtraBold.ttf').as_uri()}')}}
@font-face{{font-family:PopS;src:url('{(FONTS/'Poppins-SemiBold.ttf').as_uri()}')}}
*{{margin:0;box-sizing:border-box}}body{{overflow:hidden;position:relative}}
.l{{font-family:Lilita}}.p{{font-family:Pop}}.s{{font-family:PopS}}.a{{position:absolute}}
.pop{{paint-order:stroke;-webkit-text-stroke:14px #fff;filter:drop-shadow(0 6px 5px #0005)}}"""
def page(body, w, h, bg='transparent'):
    return f'<!doctype html><meta charset=utf-8><style>{CSS}body{{width:{w}px;height:{h}px;background:{bg}}}</style>{body}'
def books(x, base, seed, n, hmin=95, hmax=150):
    r = random.Random(seed); out = ''
    for _ in range(n):
        w, h = r.randint(22, 40), r.randint(hmin, hmax); c = r.choice(['#e4572e','#29a19c','#f3a712','#3d5a98','#a23b72','#7fb069','#eee0c5'])
        out += f'<div class=a style="left:{x}px;top:{base-h}px;width:{w}px;height:{h}px;background:linear-gradient(90deg,#0002,#fff3 30%,#0002),{c};border-radius:3px"><div class=a style="left:4px;right:4px;top:16px;height:5px;background:#fff8"></div></div>'; x += w + 2
    return out
def shelf(x, y, w, c): return f'<div class=a style="left:{x}px;top:{y}px;width:{w}px;height:20px;background:{c};border-radius:4px;box-shadow:0 14px 18px #0005"></div>'
T, O = '11 Things and places/', '06 Hands and stickers/'

# ── Backgrounds: the teacher sits in the middle, so the sides carry everything
cols = ['#e4572e','#f3a712','#29a19c','#3d7dca','#a23b72']
flags = ''.join(f'<path d="M{i*113+8} {58+44*math.sin(math.pi*(i*113+60)/1920):.0f} l98 0 l-49 92z" fill="{cols[i%5]}"/>' for i in range(17))
classroom = f"""<svg class=a width=1920 height=1080><defs><radialGradient id=g cx=.5 cy=.35 r=.8><stop offset=0 stop-color="#fff7e6"/><stop offset=1 stop-color="#f1d9ad"/></radialGradient></defs>
<rect width=1920 height=1080 fill="url(#g)"/><rect y=800 width=1920 height=280 fill="#8fc1b5"/><rect y=790 width=1920 height=16 fill="#fff"/>
<path d="M0 58 Q960 130 1920 58" stroke="#8a6d4b" stroke-width=5 fill=none />{flags}</svg>
<div class=a style="left:70px;top:235px;width:560px;height:330px;background:#2f5d50;border:18px solid #b98046;border-radius:14px;box-shadow:0 14px 26px #0005;color:#fff;text-align:center;padding-top:42px">
<div class=s style="font-size:38px;color:#ffe08a">Welcome to class!</div><div class=s style="font-size:30px;margin-top:112px;color:#d6efe7">Listen. Speak. Have fun.</div></div>
{shelf(1330,470,520,'#b98046')}{books(1350,470,3,8)}{img(O+'Earth.webp',1665,315,155)}
{shelf(1330,760,520,'#b98046')}{img(T+'Teddy bear.png',1350,575,185)}{books(1560,760,8,8)}
{img(T+'Backpack.png',90,640,200)}"""
r = random.Random(4)
stars = ''.join(f'<circle cx={r.randint(0,1920)} cy={r.randint(0,1080)} r={r.choice([1.5,2,2.5,4])} fill="#fff" opacity={r.uniform(.4,1):.2f} />' for _ in range(190))
space = f"""<svg class=a width=1920 height=1080><defs><linearGradient id=s x1=0 y1=0 x2=1 y2=1><stop offset=0 stop-color="#1a1450"/><stop offset=.55 stop-color="#3b2a8c"/><stop offset=1 stop-color="#7a3fa0"/></linearGradient>
<radialGradient id=p cx=.35 cy=.3><stop offset=0 stop-color="#ffd98a"/><stop offset=1 stop-color="#e8743b"/></radialGradient><radialGradient id=q cx=.35 cy=.3><stop offset=0 stop-color="#a6f0e6"/><stop offset=1 stop-color="#2a8fa8"/></radialGradient></defs>
<rect width=1920 height=1080 fill="url(#s)"/>{stars}<circle cx=1640 cy=300 r=150 fill="url(#p)"/><ellipse cx=1640 cy=305 rx=250 ry=46 fill=none stroke="#ffe9bd" stroke-width=18 transform="rotate(-16 1640 305)"/><path d="M1490 300 a150 150 0 0 1 300 0z" fill="url(#p)" transform="rotate(-16 1640 300)"/>
<circle cx=230 cy=900 r=190 fill="url(#q)"/><circle cx=170 cy=850 r=30 fill="#1f7d94" opacity=.5 /><circle cx=290 cy=930 r=44 fill="#1f7d94" opacity=.5 /></svg>
<div class=a style="left:75px;top:110px"><div class=l style="font-size:74px;color:#8ff0e0;text-shadow:0 5px 0 #0004">Mission English</div></div>
{img(O+'Rocket.webp',1500,660,270)}{img(T+'UFO.webp',250,440,210,-8)}"""
study = f"""<svg class=a width=1920 height=1080><defs><radialGradient id=w cx=.18 cy=.3 r=.9><stop offset=0 stop-color="#3f6f8c"/><stop offset=.5 stop-color="#28506b"/><stop offset=1 stop-color="#17344a"/></radialGradient></defs><rect width=1920 height=1080 fill="url(#w)"/></svg>
<div class=a style="left:80px;top:190px;width:560px;text-align:center"><div class=a style="left:60px;right:60px;top:125px;height:6px;border-radius:3px;background:#fff6dc;box-shadow:0 0 10px #ffd27a,0 0 30px #ffb347"></div><div class=s style="margin-top:156px;font-size:34px;color:#d5e6ef;letter-spacing:3px">ENGLISH CLASS</div></div>
{shelf(1320,330,540,'#d8b48a')}{books(1340,330,21,9)}{img(T+'Trophy.webp' if (PACK/T/'Trophy.webp').exists() else O+'Trophy.webp',1680,185,150)}
{shelf(1320,600,540,'#d8b48a')}{img(O+'Earth.webp',1345,450,150)}{books(1540,600,33,8)}
{shelf(1320,870,540,'#d8b48a')}{books(1340,870,40,7)}{img(T+'Camera.webp',1600,735,145)}
{shelf(80,870,480,'#d8b48a')}{books(100,870,55,6)}{img(T+'Rose.png',390,725,150)}"""

# ── Full-screen cards and the frame
def card(title, sub, bg, pic):
    return f"""<svg class=a width=1920 height=1080><rect width=1920 height=1080 fill="{bg}"/><g fill="#fff" opacity=.09><circle cx=180 cy=160 r=260 /><circle cx=1790 cy=930 r=330 /><circle cx=1650 cy=120 r=120 /><circle cx=330 cy=980 r=150 /></g></svg>
{pic}<div class=a style="left:0;width:1920px;top:560px;text-align:center"><div class=l style="font-size:176px;line-height:1;color:#fff;text-shadow:0 9px 0 #0003">{title}</div><div class=s style="font-size:56px;color:#fff;margin-top:34px">{sub}</div></div><div class=a style="left:620px;top:890px;width:680px;height:104px;border-radius:60px;background:#fff"></div>"""
frame = f"""<svg class=a width=1920 height=1080><defs><linearGradient id=f x1=0 y1=0 x2=1 y2=1><stop offset=0 stop-color="#ff8a3d"/><stop offset=.5 stop-color="#f2477f"/><stop offset=1 stop-color="#5a5be0"/></linearGradient></defs>
<path fill-rule=evenodd fill="url(#f)" d="M0 0H1920V1080H0Z M70 34H1850a36 36 0 0 1 36 36V1010a36 36 0 0 1 -36 36H70a36 36 0 0 1 -36 -36V70a36 36 0 0 1 36 -36Z"/></svg>
<div class="a l" style="left:0;bottom:0;background:linear-gradient(90deg,#f2477f,#a951b4);width:640px;height:114px;border-radius:0 46px 0 0"></div>{img(O+'Star.webp',1740,20,150,12,30)}{img(O+'Books.webp',1735,880,165)}"""

# ── Stickers
def bubble(lines, c, dark, pic, w=1100, h=440):
    """lines: (top, size, text, small?)"""
    t = ''.join(f'<div class="a {"s" if small else "l"}" style="left:330px;top:{y}px;font-size:{z}px;line-height:1.1;white-space:nowrap;color:{dark if small else "#fff"};{"" if small else "text-shadow:0 5px 0 #0003"}">{x}</div>' for y, z, x, small in lines)
    return f"""<div class=a style="left:30px;top:70px;width:{w-60}px;height:{h-120}px;background:{c};border:14px solid #fff;border-radius:70px;box-shadow:0 12px 18px #0005"></div>{pic}{t}"""
rays = ''.join(f'<path d="M350 350 L{350+340*math.cos(a-.12):.1f} {350+340*math.sin(a-.12):.1f} L{350+340*math.cos(a+.12):.1f} {350+340*math.sin(a+.12):.1f}Z" fill="#ffc83d"/>' for a in [i*math.tau/14 for i in range(14)])
star_rays = f'<svg class=a width=700 height=700>{rays}</svg>'
star_badge = f"""<svg class=a width=700 height=700><circle cx=350 cy=350 r=252 fill="#fff"/><circle cx=350 cy=350 r=234 fill="#5a5be0"/><circle cx=350 cy=350 r=210 fill=none stroke="#fff" stroke-width=5 stroke-dasharray="4 16" stroke-linecap=round /></svg>
{img(O+'Star.webp',255,130,190,0,30)}<div class="a l" style="left:0;width:700px;top:322px;text-align:center;color:#fff;font-size:84px;line-height:.98;text-shadow:0 5px 0 #0003">Star<br>Student</div>
<div class=a style="left:95px;width:510px;top:522px;height:98px;background:#f2477f;border:10px solid #fff;border-radius:49px;box-shadow:0 8px 12px #0005"></div>"""

def tag(box, size, color='#ffffff', text='{name}', **k): return dict(text=text, box=box, size=size, color=color, **k)
K = 480/700
# file: (html, width, height, where the name goes)
JOBS = {
 BG+'Classroom with your name': (classroom,1920,1080,tag([102,362,496,96],80)),
 BG+'Space with your name': (space,1920,1080,tag([75,195,640,105],92,align='left',shadow=6)),
 BG+'Study with your name': (study,1920,1080,tag([80,190,560,110],88,'#fff6dc',glow='#ffb347')),
 EFF+'Be right back': (card('Be right back!','Stretch, drink some water, get ready.','#2a7f8e',img('09 Food/Coffee.webp',790,170,340)),1920,1080,tag([660,890,600,104],62,'#2a7f8e')),
 EFF+'Class starts soon': (card('Class starts soon!','Get your book, a pencil and a big smile.','#e0563f',img(O+'Books.webp',790,190,340)),1920,1080,tag([660,890,600,104],62,'#e0563f')),
 EFF+'Name frame': (frame,1920,1080,tag([45,972,545,100],70)),
 EFF+'Teacher says': (bubble([(112,46,'Do it only when you hear',1),(290,108,'says…',0)],'#f3a712','#4a2f00',img(O+'Megaphone.webp',62,95,250,0,8),1100,500),1100,500,tag([330,168,700,118],108,align='left',shadow=5)),
 EFF+'Proud of you': (bubble([(190,112,'proud of you!',0)],'#29a19c','#04302d',img(O+'Thumbs up.webp',62,85,250,0,12)),1100,440,tag([330,122,690,62],46,'#04302d',text='{name} is',align='left',font='semi')),
 EFF+'Challenge': (bubble([(190,112,'Challenge!',0)],'#a23b72','#ffd9ec',img(O+'Trophy.webp',68,85,245)),1100,440,tag([330,122,690,62],46,'#ffd9ec',text="{name}'s",align='left',font='semi')),
 EFF+'Hello': (bubble([(122,46,"Hello! I'm",1)],'#5a5be0','#dfe0ff',img(O+'Wave.webp',62,85,250,0,6),1140,440),1140,440,tag([330,185,740,130],104,align='left',shadow=5)),
 '_rays': (star_rays,700,700,None), '_badge': (star_badge,700,700,None),
}
def shot(kv):
    out, (body, w, h, name) = kv
    if name: (OUT/out).parent.mkdir(parents=True, exist_ok=True); (OUT/(out+'.name.json')).write_text(json.dumps([name], indent=1), encoding='utf8')
    TMP.mkdir(parents=True, exist_ok=True); f = TMP/(Path(out).name.replace(' ','_')+'.html'); f.write_text(page(body,w,h),encoding='utf8')
    dst = (OUT if name else TMP)/(out+'.png'); prof = TMP/('prof_'+f.stem)
    dst.unlink(missing_ok=True)
    subprocess.run([EDGE,'--headless=new','--disable-gpu','--hide-scrollbars','--force-device-scale-factor=1','--default-background-color=00000000',f'--user-data-dir={prof}',f'--window-size={w},{h}',f'--screenshot={dst}',f.as_uri()],check=True,capture_output=True,timeout=60)
    # Edge hands over to another process and returns early: wait for the picture.
    for _ in range(120):
        try:
            i = Image.open(dst); i.load(); break
        except (OSError, SyntaxError): time.sleep(.25)
    else: raise SystemExit(f'no picture: {out}')
    assert i.size == (w,h),(out,i.size)
if __name__ == '__main__':
    with ThreadPoolExecutor(3) as ex: list(ex.map(shot, [j for j in JOBS.items() if not sys.argv[1:] or any(a in j[0] for a in sys.argv[1:])]))
    # Star student: the rays turn slowly behind the badge (one ray step = a perfect loop).
    ry, bd = (Image.open(TMP/f'{n}.png').convert('RGBA') for n in ('_rays','_badge'))
    N = 24; fr = []
    for k in range(N):
        f = ry.rotate(-360/14*k/N, resample=Image.BICUBIC); f.alpha_composite(bd); fr.append(f.resize((480,480),Image.LANCZOS))
    fr[0].save(OUT/(EFF+'Star student.webp'),save_all=True,append_images=fr[1:],duration=60,loop=0,quality=88,method=4)
    (OUT/(EFF+'Star student.name.json')).write_text(json.dumps([tag([round(v*K) for v in (128,532,444,78)],52*K)], indent=1), encoding='utf8')
