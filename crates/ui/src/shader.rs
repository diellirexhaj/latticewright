//! The text of the shaders. One shader follows rays through the real part: skin, solid zones and
//! every single wall of the lattice, with the same formulas as the calculation uses.
//!
//! While something moves it takes one quick picture. At rest it adds many pictures with a large lamp
//! and a bright sky.

use latticewright_engine::cells::{CELLS, Cell, Kind};
use latticewright_engine::part::{SEAT, arm};

/// What the rays run into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    Bracket,
    Wheel,
    Bar,
    /// A part from a file: distances come from a grid.
    Mesh,
    /// A block of cells without a skin.
    Block,
    /// Stiffness in every direction as a body.
    Body,
}

/// How the cells lie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lay {
    Box,
    Cylinder,
    Sphere,
}

/// Everything that needs a shader of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Variant {
    pub form: Form,
    /// Number of the cell.
    pub cell: Option<usize>,
    pub lay: Lay,
    pub moved: bool,
    pub quick: bool,
}

fn f(v: f64) -> String {
    let s = format!("{v:.7}");
    let s = s.trim_end_matches('0');
    if s.ends_with('.') { format!("{s}0") } else { s.to_string() }
}

/// Outside of the examples as formulas, the same ones as in the engine.
fn form(form: Form) -> String {
    let (bx, bz) = (f(SEAT[0]), f(SEAT[1]));
    match form {
        Form::Bracket => {
            let poly: Vec<String> = arm().iter().map(|p| format!("vec2({},{})", f(p[0]), f(p[1]))).collect();
            format!(
                "float outline(vec2 p){{float d=1e9,s=1.;vec2 v[4]=vec2[4]({});int j=3;for(int i=0;i<4;i++){{vec2 e=v[j]-v[i],w=p-v[i],b=w-e*clamp(dot(w,e)/dot(e,e),0.,1.);d=min(d,dot(b,b));bvec3 c=bvec3(p.y>=v[i].y,p.y<v[j].y,e.x*w.y>e.y*w.x);if(all(c)||!any(c))s=-s;j=i;}}
 return min(s*sqrt(d),length(p-vec2({bx},{bz}))-15.5);}}
float shape(vec3 p){{float foot=pulled(box2(p.xy,vec2(46.,22.),8.),abs(p.z-5.)-5.,.8),arm=pulled(outline(p.xz),abs(p.y)-14.,1.2),d=max(smin(foot,arm,9.),-p.z),r=length(p.xz-vec2({bx},{bz})),ay=abs(p.y);
 d=min(d,pulled(r-15.5,ay-17.,.8));float bore=min(r-7.,max(r-11.,10.-ay)),hr=length(vec2(abs(p.x)-37.5,ay-14.)),bolt=min(hr-2.75,max(hr-5.,5.5-p.z));return max(d,-min(bore,bolt));}}",
                poly.join(",")
            )
        }
        Form::Wheel => "float shape(vec3 p){float r=length(p.xy),h=abs(p.z-11.),d=pulled(r-42.,h-11.,1.2);d=max(d,3.2-length(vec2(r-43.2,h)));d=min(d,pulled(r-10.,abs(p.z-12.5)-12.5,.8));return max(d,-max(r-4.,p.x-3.2));}".into(),
        Form::Bar => "float shape(vec3 p){return pulled(box2(p.xy,vec2(60.,10.),1.),abs(p.z-10.)-10.,1.);}".into(),
        Form::Mesh => "float shape(vec3 p){return textureLod(uP,(p-uPlo)/uPsize,0.).x;}".into(),
        Form::Block => "uniform float uBlock;float shape(vec3 p){vec3 q=abs(p-vec3(0,0,uBlock*.5))-uBlock*.5;return min(max(q.x,max(q.y,q.z)),0.)+length(max(q,0.));}".into(),
        // uC = (S11, S33, 2 S12 + S66, 2 S13 + S44), times the largest stiffness.
        Form::Body => "uniform vec4 uC;float stiff(vec3 n){vec3 q=n*n;return 1./(uC.x*(q.x*q.x+q.y*q.y)+uC.y*q.z*q.z+uC.z*q.x*q.y+uC.w*q.z*(q.x+q.y));}
float shape(vec3 p){p.z-=uBody;float r=length(p);if(r<1e-3)return -1.;return (r-uBody*stiff(p/r))*.5;}"
            .into(),
    }
}

/// Values of the nine sheet functions and their slopes.
const SHEETS: [(&str, [&str; 3]); 9] = [
    ("sx*cy+sy*cz+sz*cx", ["cx*cy-sz*sx", "cy*cz-sx*sy", "cz*cx-sy*sz"]),
    ("cx+cy+cz", ["-sx", "-sy", "-sz"]),
    (
        "sx*sy*sz+sx*cy*cz+cx*sy*cz+cx*cy*sz",
        ["cx*sy*sz+cx*cy*cz-sx*sy*cz-sx*cy*sz", "sx*cy*sz-sx*sy*cz+cx*cy*cz-cx*sy*sz", "sx*sy*cz-sx*cy*sz-cx*sy*sz+cx*cy*cz"],
    ),
    ("2.*(cx*cy+cy*cz+cz*cx)-(c2x+c2y+c2z)", ["2.*(s2x-sx*(cy+cz))", "2.*(s2y-sy*(cx+cz))", "2.*(s2z-sz*(cx+cy))"]),
    ("3.*(cx+cy+cz)+4.*cx*cy*cz", ["-sx*(3.+4.*cy*cz)", "-sy*(3.+4.*cx*cz)", "-sz*(3.+4.*cx*cy)"]),
    ("4.*cx*cy*cz-(c2x*c2y+c2y*c2z+c2z*c2x)", ["2.*s2x*(c2y+c2z)-4.*sx*cy*cz", "2.*s2y*(c2x+c2z)-4.*cx*sy*cz", "2.*s2z*(c2x+c2y)-4.*cx*cy*sz"]),
    ("c2x*sy*cz+cx*c2y*sz+sx*cy*c2z", ["cx*cy*c2z-2.*s2x*sy*cz-sx*c2y*sz", "c2x*cy*cz-2.*cx*s2y*sz-sx*sy*c2z", "cx*c2y*cz-c2x*sy*sz-2.*sx*cy*s2z"]),
    (
        "s2x*cy*sz+s2y*cz*sx+s2z*cx*sy-c2x*c2y-c2y*c2z-c2z*c2x+.3",
        [
            "2.*c2x*cy*sz+s2y*cz*cx-s2z*sx*sy+2.*s2x*(c2y+c2z)",
            "2.*c2y*cz*sx+s2z*cx*cy-s2x*sy*sz+2.*s2y*(c2x+c2z)",
            "2.*c2z*cx*sy+s2x*cy*cz-s2y*sz*sx+2.*s2z*(c2x+c2y)",
        ],
    ),
    (
        "1.1*(s2x*sz*cy+s2y*sx*cz+s2z*sy*cx)-.2*(c2x*c2y+c2y*c2z+c2z*c2x)-.4*(c2x+c2y+c2z)",
        [
            "1.1*(2.*c2x*sz*cy+s2y*cx*cz-s2z*sy*sx)+.4*s2x*(c2y+c2z)+.8*s2x",
            "1.1*(2.*c2y*sx*cz+s2z*cy*cx-s2x*sz*sy)+.4*s2y*(c2x+c2z)+.8*s2y",
            "1.1*(2.*c2z*sy*cx+s2x*cz*cy-s2y*sx*sz)+.4*s2z*(c2x+c2y)+.8*s2z",
        ],
    ),
];

/// Distance in mm to the walls of a cell: `u` the place in cells, `s` the lengths of a cell.
fn cell(c: Option<&Cell>, lay: Lay) -> String {
    let Some(c) = c else { return "float lat(vec3 u,vec3 s,float w){return 1e3;}".into() };
    match c.kind {
        Kind::Sheet(n) => {
            let (value, slope) = SHEETS[n as usize];
            let names = "vec3 q=u*6.2831853,s=sin(q),c=cos(q),s2=2.*s*c,c2=1.-2.*s*s;float sx=s.x,sy=s.y,sz=s.z,cx=c.x,cy=c.y,cz=c.z,s2x=s2.x,s2y=s2.y,s2z=s2.z,c2x=c2.x,c2y=c2.y,c2z=c2.z;";
            format!(
                "float value(vec3 u){{{names}return {value};}}
float value(vec3 u,out vec3 g){{{names}g=vec3({});return {value};}}
float lat(vec3 u,vec3 s,float w){{vec3 g;float F=value(u,g);g*=6.2831853/s;float l=max(length(g),1e-6),d=F/l,m=abs(d),a=1.4*max(m,.1*uL);
 if(m>1e-5*uL){{float k=clamp(d,-.1*uL,.1*uL),q=F-value(u-k*g/(l*s));m=q*F<=0.?a:min(abs(k*F/q),a);}}return m-w*.5;}}",
                slope.join(",")
            )
        }
        Kind::Struts => {
            let straight = lay == Lay::Box;
            // Straight cells measure in cells, all others in mm along each axis.
            let mut b = "float strut(vec3 p,vec3 a,vec3 b){b-=a;p-=a;return length(p-b*clamp(dot(p,b)/dot(b,b),0.,1.));}\nfloat lat(vec3 u,vec3 s,float w){float d=1e9;".to_string();
            let k = if straight { "" } else { "*s" };
            if c.tetra {
                b += &format!(
                    "vec3 f=fract(u);const vec3 T[4]=vec3[4](vec3(.25),vec3(.75,.75,.25),vec3(.75,.25,.75),vec3(.25,.75,.75));const vec3 A[4]=vec3[4](vec3(1),vec3(1,-1,-1),vec3(-1,1,-1),vec3(-1,-1,1));for(int i=0;i<4;i++){{vec3 x=f-T[i];x-=round(x);for(int j=0;j<4;j++)d=min(d,strut(x{k},vec3(0),-A[j]*.25{k}));}}"
                );
            } else {
                b += "vec3 f=u-.5;f=abs(f-round(f));";
                if c.upright {
                    b += if straight { "d=length(.5-f.xy);" } else { "d=length((.5-f.xy)*s.xy);" };
                }
                let v = |s: &[f64]| format!("vec3({},{},{})", f(s[0]), f(s[1]), f(s[2]));
                if straight {
                    b += "if(f.x<f.y)f.xy=f.yx;if(f.y<f.z)f.yz=f.zy;if(f.x<f.y)f.xy=f.yx;";
                    for t in &c.struts[..c.count] {
                        b += &format!("d=min(d,strut(f,{},{}));", v(&t[..3]), v(&t[3..]));
                    }
                } else {
                    for t in &c.struts[..c.count] {
                        for o in ["xyz", "xzy", "yxz", "yzx", "zxy", "zyx"] {
                            b += &format!("d=min(d,strut(f*s,{}.{o}*s,{}.{o}*s));", v(&t[..3]), v(&t[3..]));
                        }
                    }
                }
            }
            b + if straight { "return d*uL-w*.5;}" } else { "return d-w*.5;}" }
        }
    }
}

fn lay(l: Lay) -> &'static str {
    match l {
        Lay::Box => "vec3 place(vec3 p,out vec3 s){s=vec3(uL);return p/uL;}",
        Lay::Cylinder => {
            "vec3 place(vec3 p,out vec3 s){p-=uMiddle;float x=dot(p,uEast),y=dot(p,uNorth),z=dot(p,uAxis),r=max(length(vec2(x,y)),1e-3);s=vec3(6.2831853*r/uCount,uL,uL);return vec3(uCount*atan(y,x)/6.2831853,z/uL,(r-uStart)/uL);}"
        }
        Lay::Sphere => {
            "vec3 place(vec3 p,out vec3 s){p-=uMiddle;float r=max(length(p),1e-3),q=max(length(p.xy),1e-3),m=max(floor(uCount*.5+.5),1.);s=vec3(6.2831853*q/uCount,3.14159265*r/m,uL);return vec3(uCount*atan(p.y,p.x)/6.2831853,m*atan(q,p.z)/3.14159265,(r-uStart)/uL);}"
        }
    }
}

pub fn head(es: bool) -> &'static str {
    if es { "#version 300 es\nprecision highp float;precision highp int;precision highp sampler3D;\n" } else { "#version 330 core\n" }
}

/// Turns a point of the moved part back into the part at rest.
const BACK: &str = "vec3 q=p;for(int i=0;i<12+min(uFrame,0);i++)q=mix(q,p-uMove*textureLod(uU,(q-uUlo)/uUsize,0.).xyz,.85);return q;";

pub fn rays(v: Variant, es: bool) -> String {
    let part = matches!(v.form, Form::Bracket | Form::Wheel | Form::Bar | Form::Mesh);
    let body = if part {
        // x: outside, y: solid zones, z: faces with a skin. Lattice distances are only a guide away
        // from the walls, so no step is longer than a tenth of a cell.
        "vec3 parts(vec3 p){float d=shape(p);vec3 s=textureLod(uP,(p-uPlo)/uPsize,0.).xyz;return vec3(d,s.y,uOpen>.5?s.z:d);}
float body(vec3 p){vec3 q=parts(p);float d=q.x;if(d<0.){float r=min(-(q.z+uSkin),q.y);if(r>-1.){vec3 s,u=place(p,s);r=min(r,min(lat(u,s,wall(p)),uL*.11));}d=max(d,r);}return d;}"
    } else if v.form == Form::Block {
        "vec3 parts(vec3 p){return vec3(shape(p),1e3,1e3);}
float body(vec3 p){float d=shape(p);if(d<.4){vec3 s,u=place(p,s);d=max(d,min(lat(u,s,uWall),uL*.11));}return d;}"
    } else {
        "vec3 parts(vec3 p){return vec3(shape(p),1e3,1e3);}\nfloat body(vec3 p){return shape(p);}"
    };
    let shade = if v.quick {
        "vec3 l=LAMP;float nl=max(dot(n,l),0.),sh=1.,q=.5;if(nl>0.){float s0,s1;vec3 so=p+n*.12;if(inbox(so,l,s0,s1))for(int i=0;i<46;i++){float h=map(so+l*q);sh=min(sh,9.*h/q);q+=clamp(h*.85,.12,6.);if(sh<.01||q>s1)break;}}sh=clamp(sh,0.,1.);sh=sh*sh*(3.-2.*sh);
 float ao=0.,w=1.;for(int i=1;i<=5+min(uFrame,0);i++){float e=.21*float(i)*float(i);ao+=w*max(e-map(p+n*e),0.)/e;w*=.62;}ao=clamp(1.-ao*.52,0.,1.);
 vec3 amb=sky(normalize(n+vec3(0,0,.35)))*mix(vec3(.10)+.25*alb,vec3(1.),ao);col=alb*(amb*.80+vec3(1.,.965,.90)*1.75*nl*sh);"
    } else {
        "float g1=fract(rnd()+float(uFrame)*.61803399),g2=fract(rnd()+float(uFrame)*.7548777),g3=fract(rnd()+float(uFrame)*.5698403),g4=fract(rnd()+float(uFrame)*.4142136);
 vec3 T=normalize(cross(LAMP,vec3(0,0,1))),U=cross(LAMP,T);float rr=sqrt(g1)*.17,an=g2*6.2831853;vec3 l=normalize(LAMP+rr*(cos(an)*T+sin(an)*U));
 float nl=max(dot(n,l),0.),sh=0.;vec3 so=p+n*(.05+px*t*.5);if(nl>0.){float s0,s1;sh=1.;if(inbox(so,l,s0,s1)&&go(so,l,s0,s1,90,.02)>=0.)sh=0.;}
 float a3=g3*6.2831853,cz=sqrt(1.-g4),sz=sqrt(g4);vec3 t1=normalize(abs(n.z)<.9?cross(n,vec3(0,0,1)):cross(n,vec3(1,0,0))),t2=cross(n,t1),d=normalize(t1*cos(a3)*sz+t2*sin(a3)*sz+n*cz);
 vec3 amb;float s0,s1,h=-1.;if(inbox(so,d,s0,s1))h=go(so,d,s0,min(s1,s0+110.),80,.03);
 if(h>=0.){vec3 hc=uMode==0||gr?uResin:alb;amb=hc*(.30+.22*smoothstep(0.,14.,h));}else if(uGround>.5&&d.z<0.)amb=uPlate*1.5;else amb=sky(d);
 col=alb*(amb*.86+vec3(1.,.965,.90)*1.85*nl*sh);
 if(!gr){vec3 hv=normalize(l+e);float nh=max(dot(n,hv),0.);col+=vec3(.045)*pow(nh,22.)*sh*nl*2.4;vec3 r=reflect(rd,n);float fr=.035+.35*pow(1.-max(dot(n,e),0.),5.);if(h<0.)col+=fr*sky(normalize(r+.25*d))*.35;}"
    };
    format!(
        "{head}layout(location=0) out vec4 O;
uniform vec3 uEye,uX,uY,uZ,uBlo,uBhi,uRamp[6],uResin,uCap,uBack,uPlate,uPlo,uPsize,uWlo,uWsize,uSlo,uSsize,uUlo,uUsize,uAlo,uAsize,uHlo,uHsize,uMiddle,uAxis,uEast,uNorth,uUp;
uniform vec2 uRes,uJitter;uniform vec4 uCut,uScale;uniform float uTan,uL,uSkin,uOpen,uCount,uStart,uWall,uMove,uStep,uGround,uFloor,uLimit,uFade,uLines,uLayer,uFine,uBody;uniform int uFrame,uMode;
uniform sampler3D uP,uW,uS,uU,uA,uH;
float smin(float a,float b,float k){{float h=max(k-abs(a-b),0.);return min(a,b)-h*h/(4.*k);}}
float box2(vec2 p,vec2 b,float r){{vec2 q=abs(p)-b+r;return min(max(q.x,q.y),0.)+length(max(q,0.))-r;}}
float pulled(float d,float h,float r){{vec2 w=vec2(d+r,h+r);return min(max(w.x,w.y),0.)+length(max(w,0.))-r;}}
{form}
{cell}
{lay}
float wall(vec3 p){{return uWall>0.?uWall:textureLod(uW,(p-uWlo)/uWsize,0.).x;}}
vec3 back(vec3 p){{{back}}}
{body}
float map(vec3 p){{p=back(p);return max(body(p),dot(p,uCut.xyz)-uCut.w);}}
// The odd limits of the loops keep compilers from writing the same code many times.
vec3 normal(vec3 p,float e){{vec3 n=vec3(0);for(int i=0;i<4+min(uFrame,0);i++){{vec3 k=2.*vec3(((i+3)>>1)&1,(i>>1)&1,i&1)-1.;n+=k*map(p+k*e);}}return normalize(n);}}
bool inbox(vec3 o,vec3 d,out float a,out float b){{vec3 i=1./d,x=(uBlo-o)*i,y=(uBhi-o)*i,l=min(x,y),h=max(x,y);a=max(max(l.x,l.y),max(l.z,0.));b=min(h.x,min(h.y,h.z));return b>a;}}
float go(vec3 o,vec3 d,float t,float t1,int n,float eps){{for(int i=0;i<n;i++){{float h=map(o+d*t);if(h<eps)return t;t+=max(h*uStep,eps*.7);if(t>t1)return -1.;}}return -1.;}}
uint seed;float rnd(){{seed=seed*747796405u+2891336453u;uint w=((seed>>((seed>>28u)+4u))^seed)*277803737u;return float((w>>22u)^w)/4294967296.;}}
const vec3 LAMP=vec3(-.44036,-.52505,.72829);
vec3 sky(vec3 d){{float u=smoothstep(-.35,1.,d.z);return vec3(.98,.99,1.)*mix(.22,1.02,u)+vec3(1.,.985,.96)*1.1*smoothstep(.80,.97,dot(d,vec3(.90225,-.25062,.35087)))+vec3(.63)*smoothstep(.86,.98,dot(d,vec3(-.78072,.48795,.39036)));}}
vec3 ramp(float t){{t=clamp(t,0.,1.)*5.;int i=int(min(t,4.));return mix(uRamp[i],uRamp[i+1],t-float(i));}}
vec3 plate(vec2 p,float t){{p/=uLines;t/=uLines;float px=t*uTan*2./uRes.y;vec2 a=abs(fract(p+.5)-.5),b=abs(fract(p/5.+.5)-.5)*5.;float l=min(a.x,a.y),m=min(b.x,b.y),w=max(.010,px*.6);
 return uPlate*(1.+.42*(1.-smoothstep(w,w+px,l))*clamp(.022/px,0.,1.)+.7*(1.-smoothstep(w*1.4,w*1.4+px,m)));}}
float near(sampler3D s,vec3 lo,vec3 size,vec3 p){{vec3 c=(p-lo)/size;if(any(lessThan(c,vec3(0)))||any(greaterThan(c,vec3(1))))return 0.;return 1.-smoothstep(.25,.45,textureLod(s,c,0.).x);}}
void main(){{
 vec2 fc=gl_FragCoord.xy;seed=uint(fc.x)*1973u+uint(fc.y)*9277u+uint(uFrame)*26699u+1u;rnd();
 vec2 uv=(2.*(fc+uJitter)-uRes)/uRes.y*uTan;vec3 rd=normalize(uZ+uv.x*uX+uv.y*uY),ro=uEye,e=-rd;
 float a,b,t=-1.,px=uTan*2./uRes.y;if(inbox(ro,rd,a,b))t=go(ro,rd,a,b,{looks},max(.012,px*a*.22));
 float tg=uGround>.5&&rd.z<0.?(uFloor-ro.z)/rd.z:-1.;bool gr=t<0.&&tg>0.;
 vec3 col;if(t<0.&&!gr){{O=vec4(uBack,1.);return;}}
 if(gr)t=tg;vec3 p=ro+rd*t,n,alb;
 if(gr){{n=vec3(0,0,1);alb=plate(p.xy,t);p.z=uFloor+.01;}}
 else{{
  vec3 q=back(p),z=parts(q);float cap=step(-.05-px*t*.5,dot(q,uCut.xyz)-uCut.w);bool skin=z.x>-.1;
  n=cap>.5&&uMove==0.?uCut.xyz:normal(p,skin&&cap<.5?max(uFine,px*t*.35):max(.02,px*t*.35));if(dot(n,rd)>0.)n=normalize(n-rd*dot(n,rd)*1.02);
  alb=mix(uResin,uCap,cap);
  if(uMode==1)alb=ramp(textureLod(uS,(q-n*.2-uSlo)/uSsize,0.).x/uScale.y);
  else if(uMode==2){{if(cap>.5||!skin){{float w=z.y<0.||z.z>-uSkin-.02?-1.:wall(q);alb=w<0.?uResin*.55:ramp((w-uScale.x)/(uScale.y-uScale.x));if(w>0.&&w<uLimit){{float k=step(.5,fract(dot(q,vec3(.7))*1.2));alb=mix(vec3(.62,.05,.03),vec3(.9,.55,.4),k);}}}}else alb=uResin*.8;}}
  else if(uMode==3)alb=ramp(length(q-vec3(0,0,uBody))/uBody/1.05);
  if(cap<.5&&skin){{alb=mix(alb,vec3(.18,.72,.50),.62*near(uA,uAlo,uAsize,q));alb=mix(alb,vec3(.55,.85,.72),.35*near(uH,uHlo,uHsize,q));}}
  // Printed layers, only where a layer is wider than a pixel.
  if(uLayer>0.){{float along=dot(n,uUp),la=smoothstep(.16,.05,px*t*.2/uLayer)*(1.-cap)*(1.-abs(along)),ph=fract(dot(q,uUp)/uLayer)-.5;n=normalize(n+uUp*ph*.55*la);alb*=1.-.10*la*smoothstep(.36,.5,abs(ph));}}
 }}
 {shade}
 if(gr)col=mix(col,uBack,smoothstep(uFade,uFade*2.6,length(p.xy-.5*(uBlo.xy+uBhi.xy))));
 O=vec4(min(col,vec3(6.)),1.);
}}",
        head = head(es),
        form = form(v.form),
        cell = cell(v.cell.map(|c| &CELLS[c]), v.lay),
        lay = lay(v.lay),
        back = if v.moved { BACK } else { "return p;" },
        looks = if v.quick { 170 } else { 260 },
    )
}

pub fn corners(es: bool) -> String {
    format!("{}void main(){{vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);gl_Position=vec4(p,0,1);}}", head(es))
}

/// From light to the screen. The last channel counts how many pictures lie on top of each other.
pub fn screen(es: bool) -> String {
    format!(
        "{}out vec4 O;uniform sampler2D uT;uniform vec2 uSize;
vec3 tone(vec3 x){{return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}}
void main(){{vec4 c=texture(uT,gl_FragCoord.xy/uSize);vec3 x=tone(c.rgb/max(c.a,1.)*.62);x=mix(x*12.92,1.055*pow(x,vec3(1./2.4))-.055,step(.0031308,x));
 float n=fract(sin(dot(gl_FragCoord.xy,vec2(12.9898,78.233)))*43758.5453);O=vec4(x+(n-.5)/255.,1.);}}",
        head(es)
    )
}
