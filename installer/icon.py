# Draws icon.ico: python3 installer/icon.py. The sun and cloud have the shapes and colours of
# draw_icon in src/tray.rs. Needs Pillow.
from PIL import Image
def draw(size):
    im=Image.new("RGBA",(size,size)); px=im.load(); edge=.75/size
    d=lambda x,y,cx,cy,r:min(1,max(0,(r-((x-cx)**2+(y-cy)**2)**.5)/edge+.5))
    for j in range(size):
        for i in range(size):
            x,y=(i+.5)/size,(j+.5)/size
            sun=d(x,y,.64,.36,.26); base=1. if .26<=x<=.76 and .62<=y<=.88 else 0.
            c=max(d(x,y,.24,.70,.18),d(x,y,.46,.58,.23),d(x,y,.76,.71,.17),base)
            px[i,j]=tuple(int((s*(1-c)+k*c)*255) for s,k in ((1,.95),(.78,.97),(.2,1)))+(int(max(sun,c)*255),)
    return im
import io,struct
def tile(size):
    S=size*4; g=Image.new("RGBA",(1,S))
    for y in range(S):
        t=y/S; g.putpixel((0,y),tuple(int(a+(b-a)*t) for a,b in ((38,122),(102,184),(184,236)))+(255,))
    from PIL import ImageDraw
    m=Image.new("L",(S,S)); ImageDraw.Draw(m).rounded_rectangle((0,0,S-1,S-1),S*.22,fill=255)
    out=Image.new("RGBA",(S,S)); out.paste(g.resize((S,S)),(0,0),m)
    k=int(S*.80); a=draw(k); out.alpha_composite(a,((S-k)//2,(S-k)//2-int(S*.02)))
    return out.resize((size,size),Image.LANCZOS)
sizes=[16,20,24,32,40,48,64,256]; blobs=[]
for s in sizes:
    b=io.BytesIO(); im=tile(s)
    if s==256: im.save(b,"PNG"); blobs.append(b.getvalue()); continue
    im.save(b,"ICO",sizes=[(s,s)],bitmap_format="bmp"); b=bytearray(b.getvalue()[22:]); b[20:32]=bytes(12); blobs.append(bytes(b))
out=struct.pack("<3H",0,1,len(sizes)); off=6+16*len(sizes)
for s,b in zip(sizes,blobs):
    out+=struct.pack("<4B2H2I",s%256,s%256,0,0,1,32,len(b),off); off+=len(b)
open("installer/icon.ico","wb").write(out+b"".join(blobs))
