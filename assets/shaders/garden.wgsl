// SPDX-License-Identifier: AGPL-3.0-or-later
struct Camera {
 vp:mat4x4f, inv:mat4x4f, light:mat4x4f,
 eye:vec4f, sun:vec4f, sky:vec4f, haze:vec4f, dirt:vec4f, blade:vec4f,
}
@group(0) @binding(0) var<uniform> c: Camera;
@group(0) @binding(1) var botany: texture_2d<f32>;
@group(0) @binding(2) var canopy: texture_2d<f32>;
@group(0) @binding(3) var fabric: sampler;
@group(0) @binding(4) var shadow_map: texture_depth_2d;
@group(0) @binding(5) var shadows: sampler_comparison;
@group(0) @binding(6) var boxwood: texture_2d<f32>;
@group(0) @binding(7) var gravel: texture_2d<f32>;

struct In {
 @location(0) p:vec3f, @location(1) n:vec3f, @location(2) paint:vec4f,
 @location(3) origin:vec4f, @location(4) turn:vec4f, @location(5) surface:vec3f
}
struct Out {
 @builtin(position) clip:vec4f, @location(0) p:vec3f, @location(1) n:vec3f,
 @location(2) tint:vec4f, @location(3) uv:vec2f, @location(4) local:vec3f,
 @location(5) @interpolate(flat) kind:u32, @location(6) @interpolate(flat) zone:u32
}
fn spin(p:vec3f,cs:vec2f)->vec3f{
 return vec3f(p.x*cs.x-p.z*cs.y,p.y,p.z*cs.x+p.x*cs.y);
}
fn vertex(v:In)->Out {
 var o:Out;
 o.kind=u32(v.surface.z);
 o.zone=u32(v.turn.w);
 o.local=v.p;
 o.uv=v.surface.xy;
 o.n=spin(v.n,v.turn.xy);
 o.p=v.origin.xyz+spin(v.p*v.origin.w,v.turn.xy);
 o.tint=vec4f(v.paint.rgb*v.turn.z,v.paint.w);
 if (o.kind>=3u && o.kind<=7u) {
    let wind=sin(c.eye.w*1.63+dot(o.p.xz,vec2f(1.3,1.05)))+0.33*sin(o.p.z*3.4+c.eye.w*2.7);
    o.p.x+=wind*(v.p.y+0.51)*v.origin.w*0.027;
 }else if(o.kind==10u){
    let axis=normalize(c.eye.xyz-v.origin.xyz);
    let tangent=normalize(cross(vec3f(0.,1.,0.),axis));
    let rise=cross(axis,tangent);
    let twinkle=0.83+0.24*sin(c.eye.w*4.+v.turn.x*14.);
    o.p=v.origin.xyz+(tangent*v.p.x+rise*v.p.y)*v.origin.w*twinkle;
 }else if(o.kind==11u){
    o.p=v.origin.xyz+spin(vec3f(v.p.x*0.82,0.013,v.p.y)*v.origin.w,v.turn.xy);
 }
 o.clip=c.vp*vec4f(o.p,1.);
 return o;
}
@vertex fn model(v:In)->Out{return vertex(v);}
struct Shadow{
 @builtin(position) p:vec4f,@location(0) uv:vec2f,@location(1) @interpolate(flat) kind:u32
}
@vertex fn shadow_vertex(v:In)->Shadow {
 let o=vertex(v);
 return Shadow(c.light*vec4f(o.p,1.),o.uv,o.kind);
}
fn plants(kind:u32,uv:vec2f,dx:vec2f,dy:vec2f)->vec4f{
 if(kind==7u){
    let tex=textureSampleGrad(canopy,fabric,uv,dx,dy);
    return vec4f(tex.rgb,smoothstep(0.82,0.97,tex.a));
 }
 return textureSampleGrad(botany,fabric,uv,dx,dy);
}
@fragment fn cast_leaf(o:Shadow){
 let dx=dpdx(o.uv);
 let dy=dpdy(o.uv);
 if(o.kind>=3u && o.kind<=7u && plants(o.kind,o.uv,dx,dy).a<0.52){discard;}
}
@fragment fn glimmer(o:Out)->@location(0) vec4f{
 let st=o.uv-0.5;
 let d=dot(st,st);
 if(o.kind==11u){return vec4f(0.04,0.02,0.005,1.)*exp(-d*19.)*o.tint.r;}
 let flicker=exp(-d*24.)*0.37+exp(-d*420.)*1.5;
 return vec4f(vec3f(1.,0.67,0.24)*flicker*o.tint.x,0.);
}
fn hash(p:vec2f)->f32{
 var v=fract(p.xyx*0.1031);
 v+=dot(v,v.yzx+33.33);
 return fract((v.x+v.y)*v.z);
}
fn noise(st:vec2f)->f32{
 let i=floor(st);let f=fract(st);let u=f*f*(3.-2.*f);
 return mix(mix(hash(i),hash(i+vec2f(1.,0.)),u.x),mix(hash(i+vec2f(0.,1.)),hash(i+1.),u.x),u.y);
}
fn sunlit(p:vec3f,n:vec3f)->f32{
 let pos=c.light*vec4f(p+n*c.blade.w,1.);
 let uv=pos.xy*vec2f(0.5,-0.5)+0.5;
 let z=pos.z-0.00055;
 let texel=1./vec2f(textureDimensions(shadow_map));
 var light=textureSampleCompareLevel(shadow_map,shadows,uv,z);
 if(texel.x<0.001){
    light=(light+textureSampleCompareLevel(shadow_map,shadows,uv+vec2f(0.9,0.5)*texel,z)
          +textureSampleCompareLevel(shadow_map,shadows,uv+vec2f(-0.9,0.5)*texel,z)
          +textureSampleCompareLevel(shadow_map,shadows,uv-vec2f(0.,0.95)*texel,z))*0.25;
 }
 let fade=smoothstep(0.87,1.,max(abs(pos.x),abs(pos.y)));
 return mix(light,1.,fade);
}
fn closest_bank(local:vec2f,mask:u32)->f32{
 var border=1.;
 if((mask&1u)!=0u){border=min(border,0.5+local.x);}
 if((mask&2u)!=0u){border=min(border,0.5-local.x);}
 if((mask&4u)!=0u){border=min(border,0.5+local.y);}
 if((mask&8u)!=0u){border=min(border,0.5-local.y);}
 return border;
}
@fragment fn paint(o:Out,@builtin(front_facing) front:bool)->@location(0) vec4f{
 let ray=o.p-c.eye.xyz;
 let r=max(0.001,length(ray));
 let view=-ray/r;
 let sun=c.sun.xyz;
 let half_v=normalize(sun+view);
 let kind=o.kind;
 let zone=o.zone%4u;
 let foliage=kind>=3u && kind<=7u;
 let dx=dpdx(o.uv);
 let dy=dpdy(o.uv);
 let wall_uv=vec2f(o.p.x+o.p.z+o.p.y*0.047,-o.p.y)*0.68;
 let wx=dpdx(wall_uv);
 let wy=dpdy(wall_uv);
 let path_uv=o.p.xz*0.46;
 let gx=dpdx(path_uv);
 let gy=dpdy(path_uv);
 var n=normalize(o.n);
 var base=o.tint.rgb;
 var occ=1.;
 var transmission=0.;
 var spec=0.09;
 var gloss=18.;
 var emission=o.tint.w;
 let mushroom=select(0.,1.,zone==3u);
 let atmosphere=c.haze.w;
 let canopy_uv=o.p.xz-o.p.y*sun.xz/sun.y+c.eye.w*0.012;
 let spot=noise(canopy_uv*2.35)*0.57+noise(canopy_uv*6.8)*0.27+noise(canopy_uv*18.)*0.16;
 let dapple=smoothstep(0.37,0.58,spot);
 let visible=sunlit(o.p,n);
 let sunlight=visible*(0.23+0.77*dapple);
 if(kind==1u){
    let gravel_tex=textureSampleGrad(gravel,fabric,path_uv,gx,gy).rgb;
    let grain=noise(o.p.xz*15.)-0.5;
    let clay=noise(o.p.xz*2.1);
    let border=closest_bank(o.local.xz,o.zone/4u);
    let verge=1.-smoothstep(0.07,0.21,border+0.085*grain+0.087*(clay-0.5));
    let surface=mix(gravel_tex*vec3f(0.97,0.93,0.94),c.dirt.xyz,0.11);
    base=mix(surface,c.blade.rgb*(0.73+0.52*clay+0.39*grain),verge);
    occ=0.49+0.51*smoothstep(0.02,0.23,border);
    spec=0.085+0.095*clay;
    gloss=39.;
 }else if(kind==2u){
    let tex=textureSampleGrad(boxwood,fabric,wall_uv,wx,wy);
    base=tex.rgb*o.tint.z+tex.rgb*vec3f(0.52,0.58,0.62);
    let cool=select(0.,1.,zone==1u);
    base*=mix(vec3f(1.08,1.04,0.92),vec3f(0.81,1.08,1.37),cool);
    base=mix(base,base.g*vec3f(0.35,0.85,0.99),0.63*mushroom);
    occ=(0.62+0.38*smoothstep(0.,1.3,o.p.y))*(0.92+0.1*noise(o.p.xz*3.+o.p.y));
    transmission=0.28;
    spec=0.03;
 }else if(foliage){
    let tex=plants(kind,o.uv,dx,dy);
    if(tex.a<0.49){discard;}
    if(!front){n=-n;}
    let leaf=kind==3u||kind==6u||kind==7u;
    let rim=pow(1.-clamp(dot(n,view),0.,1.),2.);
    base=tex.rgb*o.tint.rgb;
    if(leaf){
        base=mix(base,base.g*vec3f(0.31,0.91,0.98),0.58*mushroom);
        if(zone==1u){base*=vec3f(0.74,0.98,1.15);}
        if(kind==7u){base*=vec3f(0.82,0.94,1.04);}
        if(kind==6u){base*=vec3f(0.75,0.9,1.);}
        occ=0.72+0.28*smoothstep(0.02,1.54,o.p.y);
    }else{
        base*=vec3f(1.04,1.02,1.06);
        occ=0.98;
    }
    spec=select(0.045,0.11,leaf);
    transmission=select(0.29,0.55,leaf);
    gloss=34.;
    base+=rim*0.026;
 }else if(kind==8u){
    // Fine, tapered streaks follow the local surface of the moving coat.
    let st=vec2f(o.local.x+o.local.z*0.73,o.local.y);
    let comb=st.x+0.13*st.y+noise(st*21.)*0.014;
    let grain=noise(vec2f(comb*510.,st.y*101.));
    base*=0.93+grain*0.15;
    occ=0.84+0.16*smoothstep(0.,0.35,o.p.y);
    spec=select(0.07,0.32,base.g<0.18);
    gloss=select(21.,86.,base.g<0.18);
 }else{
    let st=vec2f(o.p.x+o.p.z,o.p.y);
    if(kind==9u){
        let grit=noise(st*69.)+noise(st*16.);
        base*=0.63+0.37*grit;
        occ=0.55+0.45*smoothstep(0.,0.17,o.p.y);
    }else if(kind==12u){
        let timber=noise(st*vec2f(48.,6.)+4.*noise(st*2.));
        base*=0.84+timber*0.32;
    }else if(kind==13u){
        base*=0.91+0.18*noise(st*35.);
        gloss=41.;spec=0.17;
    }
 }
 let facing=clamp(dot(sun,n),0.,1.);
 let backlit=max(0.,dot(-n,sun))*transmission;
 let thin=select(0.,0.11,foliage);
 let ambient=mix(vec3f(0.75,0.83,0.95),vec3f(0.84,0.86,1.03),atmosphere);
 let bounce=ambient*(0.94+0.1*n.y)+vec3f(0.11,0.064,0.012)*max(-n.y,0.);
 let warmth=vec3f(1.,0.84,0.52);
 let sheen=spec*pow(max(0.,dot(n,half_v)),gloss);
 var lit=base*occ*(bounce+warmth*sunlight*(0.67*facing+0.62*backlit+thin));
 lit+=warmth*(sunlight*sheen+0.064*backlit);
 if(kind==8u){
    let edge=pow(1.-saturate(dot(n,view)),2.65);
    lit=base*(vec3f(0.97,0.94,0.93)+0.13*n.y+sunlight*facing*warmth*0.33)*occ;
    lit+=warmth*edge*(0.14+0.33*facing)+sheen*sunlight;
 }
 if(kind==2u || (foliage && kind!=4u && kind!=5u)){
    lit+=warmth*max(0.,o.p.y-1.6)*0.056*sunlight;
 }
 let beam=pow(max(0.,dot(ray/r,sun)),10.);
 lit=mix(lit,base*1.22,saturate(emission));
 lit+=warmth*(beam*0.15+emission*emission*0.11);
 let mist=smoothstep(0.07,1.,r/c.sun.w);
 lit=mix(lit,c.haze.rgb,mist);
 lit=mix(lit,vec3f(1.,0.88,0.54),0.16*c.sky.w);
 return vec4f(lit,1.);
}

struct Sky{@builtin(position) p:vec4f,@location(0) d:vec3f}
@vertex fn sky_vertex(@builtin(vertex_index)i:u32)->Sky{
 let ndc=vec2f(f32((i<<1u)&2u),f32(i&2u))*2.-1.;
 let p=c.inv*vec4f(ndc,1.,1.);
 return Sky(vec4f(ndc,1.,1.),p.xyz/p.w-c.eye.xyz);
}
@fragment fn clouds(v:Sky)->@location(0) vec4f{
 let d=normalize(v.d);let sun=max(0.,dot(d,c.sun.xyz));
 let plane=d.xz/max(0.09,d.y)+c.eye.w*0.002;
 let cloud=noise(plane*1.5)*0.56+noise(plane*3.4)*0.28+noise(plane*9.)*0.12+noise(plane*19.)*0.04;
 var s=mix(c.haze.rgb,c.sky.rgb,smoothstep(-0.09,0.46,d.y));
 s=mix(s,vec3f(1.,0.985,0.953),smoothstep(0.54,0.69,cloud)*smoothstep(0.,0.34,d.y));
 s+=vec3f(1.,0.85,0.51)*(0.47*pow(sun,16.)+pow(sun,560.));
 return vec4f(s,1.);
}
