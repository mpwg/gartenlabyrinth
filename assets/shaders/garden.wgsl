// SPDX-License-Identifier: AGPL-3.0-or-later
struct Camera {
 vp:mat4x4f, inv:mat4x4f, light:mat4x4f,
 eye:vec4f, sun:vec4f, sky:vec4f, haze:vec4f, dirt:vec4f, blade:vec4f,
 lamps:array<vec4f,6>, quality:vec4f, wave:vec4f, wakes:array<vec4f,4>,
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
// Subpixel hairs need interpolation inside covered samples, even when
// the pixel centre falls well outside a narrow triangle.
struct Out {
 @builtin(position) clip:vec4f, @location(0) @interpolate(perspective,centroid) p:vec3f, @location(1) @interpolate(perspective,centroid) n:vec3f,
 @location(2) @interpolate(perspective,centroid) tint:vec4f, @location(3) @interpolate(perspective,centroid) uv:vec2f, @location(4) @interpolate(perspective,centroid) local:vec3f,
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
 let t=c.eye.w;
 if ((o.kind>=3u && o.kind<=7u) || o.kind==15u || o.kind==14u || o.kind==17u || o.kind==19u) {
    // Broad gusts pass through the canopy. Stems bend most at the tips.
    let phase=dot(v.origin.xz,vec2f(1.3,1.05))+0.68*v.origin.y;
    let gust=sin(t*1.27+phase)+0.4*sin(phase*1.6+t*2.68);
    let flutter=sin(dot(o.p,vec3f(2.4,4.,1.1))+3.7*t);
    var stem=(v.p.y+0.51)*v.origin.w*0.039;
    if(o.kind==14u || o.kind==15u){stem=(v.p.y+0.13)*v.origin.w*0.095;}
    if(o.kind==17u){stem=-v.p.y*v.origin.w*0.145;}
    if(o.kind==19u){stem=max(v.p.y,0.)*v.origin.w*0.19;}
    o.p.x+=stem*(gust+0.24*flutter);
    o.p.z+=stem*(0.39*flutter+0.41*cos(phase+t*1.19));
    // Keep roots in place. The same deformation runs in the shadow pass.
    if(o.p.y<1.6){
        let near=o.p.xz-c.eye.xz;
        let guide=o.p.xz-c.quality.zw;
        let weight=saturate(stem*13.)*(1.-smoothstep(0.35,1.55,o.p.y));
        let press=near*(1.-smoothstep(0.02,0.84,dot(near,near)))*0.43
                +guide*(1.-smoothstep(0.01,0.53,dot(guide,guide)))*0.35;
        o.p+=vec3f(press.x,-dot(press,press)*2.,press.y)*weight;
    }
    o.n=normalize(o.n+vec3f(0.,stem*gust*o.n.x,0.));
 }else if(o.kind==18u) {
    let roll=t*4.3+v.turn.x*2.3+v.origin.x;
    let q=vec2f(cos(roll),sin(roll));
    o.p=v.origin.xyz+spin(vec3f(v.p.x,q.x*v.p.y-q.y*v.p.z,q.y*v.p.y+q.x*v.p.z)*v.origin.w,v.turn.xy);
    o.n=spin(vec3f(v.n.x,q.x*v.n.y-q.y*v.n.z,q.y*v.n.y+q.x*v.n.z),v.turn.xy);
 }else if(o.kind==16u){
    let u=o.uv.x;
    var edge=1.;
    if((o.zone&4u)!=0u){edge*=smoothstep(0.,0.073,u);}
    if((o.zone&8u)!=0u){edge*=smoothstep(0.,0.073,1.-u);}
    let waves=sin(dot(o.p.xz,vec2f(18.,-26.))+c.eye.w*3.1)
              +sin(dot(o.p.xz,vec2f(-29.,-13.))+c.eye.w*2.7);
    o.p.y+=o.local.y*(waves*0.154-1.6*(1.-edge));
 }else if(o.kind==10u || o.kind==21u){
    let axis=normalize(c.eye.xyz-v.origin.xyz);
    let tangent=normalize(cross(vec3f(0.,1.,0.),axis));
    let rise=cross(axis,tangent);
    let twinkle=select(1.,0.9+0.24*sin(c.eye.w*4.+v.turn.x*14.+v.origin.x*3.),o.kind==10u);
    o.p=v.origin.xyz+(tangent*v.p.x+rise*v.p.y)*v.origin.w*twinkle;
 }else if(o.kind==11u){
    o.p=v.origin.xyz+spin(vec3f(v.p.x*0.82*v.origin.w,0.004,v.p.y*v.origin.w),v.turn.xy);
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
 if(o.kind==21u){
    let curl=noise(st*5.+o.p.xz*1.7-c.eye.w*0.47);
    let opacity=exp(-d*16.)*o.tint.r*(0.39+curl*0.98);
    return vec4f(1.,0.89,0.77,1.)*opacity;
 }
 let core=exp(-d*320.)*1.7;
 let star=exp(-64.*min(abs(st.x),abs(st.y))-d*17.);
 let flicker=exp(-d*22.)*0.32+core+star*0.79;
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
fn stone_grain(p:vec3f,n:vec3f)->f32{
 let weights=n*n;
 return dot(weights,vec3f(noise(p.zy),noise(p.xz),noise(p.xy)));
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
// Replaced by a hardware ray query in the optional Metal water pipeline.
fn mirror_sample(p:vec3f,d:vec3f,sky:vec3f,range:f32)->vec3f{
    var glow=vec3f(0.);
    for(var i=0u;i<6u;i++){
        let delta=c.lamps[i].xyz-p;
        let dist=max(0.001,length(delta));
        let glint=pow(saturate(dot(delta/dist,d)),86.);
        glow+=glint*c.lamps[i].w/(1.+dist);
    }
    return sky+glow*vec3f(1.,0.67,0.29);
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
 let projected=o.p.xz-o.p.y*sun.xz/sun.y;
 let canopy_uv=projected+0.079*sin(c.eye.w*1.48+projected.yx*0.93)+0.042*sin(2.08*c.eye.w+projected*2.23);
 let spot=noise(canopy_uv*1.57)*0.58+noise(canopy_uv*4.3)*0.28+noise(canopy_uv*11.)*0.14;
 let dapple=smoothstep(0.32,0.6,spot);
 let visible=sunlit(o.p,n);
 let sunlight=visible*(0.18+0.82*dapple);
 if(kind==1u){
    let gravel_tex=textureSampleGrad(gravel,fabric,path_uv,gx,gy).rgb;
    let grain=noise(o.p.xz*15.)-0.5;
    let clay=noise(o.p.xz*2.1);
    let border=closest_bank(o.local.xz,o.zone/4u);
    let verge=1.-smoothstep(0.07,0.21,border+0.085*grain+0.087*(clay-0.5));
    let sand=noise(o.p.xz*172.);
    let surface=mix(gravel_tex*vec3f(1.,0.93,0.89),c.dirt.xyz,0.17)*(0.91+0.17*sand);
    n=normalize(n+vec3f(grain,0.,sand-0.5)*0.28);
    base=mix(surface,c.blade.rgb*(0.73+0.52*clay+0.39*grain),verge);
    occ=0.44+0.56*smoothstep(0.03,0.26,border);
    spec=0.085+0.095*clay;
    gloss=39.;
 }else if(kind==16u){
    let flow=o.p.xz+vec2f(0.06,0.12)*c.eye.w;
    let ripple=vec2f(noise(flow*13.),noise((o.p.zx-flow*0.45)*18.))-0.5;
    // Four water bands: paw ripples, moving reflections, environment
    // colour, then a soft sky tint. Fade ray hits into the bank lighting.
    let reach=11.-c.quality.y*3.;
    let close=1.-smoothstep(3.,6.,r);
    var slope=ripple*0.059*(1.-smoothstep(reach,reach+5.,r));
    var ring=0.;
    for(var k=0u;k<4u && close>0.;k++){
        let wake=c.wakes[k];
        let drift=o.p.xz-wake.xy;
        let radius=length(drift);
        let phase=radius-wake.z*0.69;
        let envelope=close*wake.w*exp(-phase*phase*92.)*(1.-smoothstep(0.16,1.08,wake.z));
        slope+=drift/max(radius,0.001)*sin(phase*72.)*envelope*0.077;
        ring+=envelope*pow(max(0.,cos(phase*72.)),4.);
    }
    n=normalize(vec3f(slope.x,1.,slope.y));
    let reflection=reflect(-view,n);
    let fresnel=0.46+0.50*pow(1.-saturate(dot(n,view)),2.);
    let grove=noise(reflection.xz*4.2+o.p.xz*0.37);
    let clear=mix(vec3f(0.11,0.29,0.23),c.sky.rgb*vec3f(0.8,0.94,0.86),smoothstep(0.24,0.72,grove));
    let traced=1.-smoothstep(reach-2.4,reach,r);
    let far=mix(clear,c.sky.rgb*0.84,smoothstep(reach,reach+5.,r));
    let mirror=mix(far,mirror_sample(o.p,reflection,clear,reach*traced),traced);
    let bed=textureSampleGrad(gravel,fabric,path_uv+slope*0.41,gx,gy).rgb;
    let lens=pow(1.-abs(noise(flow*10.+ripple*0.25)-0.5),12.);
    let bank=smoothstep(0.73,1.,abs(o.uv.y));
    let floor=mix(bed*vec3f(0.36,0.69,0.73),bed*vec3f(0.88,0.82,0.74),bank);
    base=mix(floor,mirror,fresnel*(1.-bank*0.78));
    base+=vec3f(0.032,0.046,0.027)*lens*traced+vec3f(0.46,0.33,0.13)*ring;
    occ=1.-0.16*bank;
    gloss=176.;spec=1.28;
    let sparkle=smoothstep(0.65,0.76,grove)*pow(lens,3.);
    base+=vec3f(1.,0.89,0.68)*sparkle*0.12*traced;
 }else if(kind==2u){
    let tex=textureSampleGrad(boxwood,fabric,wall_uv,wx,wy);
    base=tex.rgb*o.tint.z+tex.rgb*vec3f(0.52,0.58,0.62);
    let cool=select(0.,1.,zone==1u);
    base*=mix(vec3f(1.08,1.04,0.92),vec3f(0.81,1.08,1.37),cool);
    base=mix(base,base.g*vec3f(0.35,0.85,0.99),0.63*mushroom);
    occ=(0.62+0.38*smoothstep(0.,1.3,o.p.y))*(0.92+0.1*noise(o.p.xz*3.+o.p.y));
    let cuticle=smoothstep(0.19,0.49,tex.g);
    n=normalize(n+vec3f(cuticle-0.45,0.18,cuticle-0.33)*0.37);
    transmission=0.34;
    spec=0.06*cuticle;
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
 }else if(kind==17u || kind==18u || kind==19u){
    n=faceForward(n,-view,n);
    transmission=0.78;
    spec=0.17;gloss=38.;
    if(kind==19u){
        occ=0.51+0.49*smoothstep(0.,0.24,o.local.y);
    }
    if(kind==18u && (zone==1u || zone==3u)){base=base.bgr*vec3f(1.21,1.07,1.12);}
 }else if(kind==20u){
    let tiles=noise(vec2f(56.*(o.local.x+o.local.z),o.local.y*127.));
    base*=0.93+tiles*0.14;
    spec=0.2;gloss=44.;
    occ=0.53+0.47*smoothstep(0.,0.18,o.local.y);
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
        let grit=stone_grain(o.p*151.,n)+stone_grain(o.p*74.,n)+stone_grain(o.p*31.,n);
        let flecks=smoothstep(0.68,0.88,stone_grain(o.p*24.,n)+0.13*n.y);
        base*=0.56+0.25*grit;
        base=mix(base,vec3f(0.38,0.49,0.12)*grit*0.68,flecks*0.68);
        occ=0.33+0.67*smoothstep(0.,0.098,o.p.y);
        spec=0.16;gloss=45.;
    }else if(kind==12u){
        let timber=noise(st*vec2f(48.,6.)+4.*noise(st*2.));
        base*=0.84+timber*0.32;
        if(base.r>base.g && emission<0.1 && r<8.){
            let fibre=st*vec2f(33.,3.8)+3.6*noise(st*3.);
            let furrow=1.-smoothstep(0.,0.105,abs(noise(fibre)-0.47));
            base*=1.-0.19*furrow*(1.-smoothstep(4.,8.,r));
        }
    }else if(kind==22u){
        if(base.g>base.r*1.18 && base.b>base.r*1.12 && base.g>0.25 && emission<0.1){
            // Offset the crescent at each row of tiny enamel scales.
            let shell=vec2f(o.local.x+0.74*o.local.z,o.local.y)*vec2f(47.,66.);
            let cell=fract(shell+vec2f(0.5*floor(shell.y),0.))-0.5;
            let arc=cell.y-0.42+cell.x*cell.x*1.36;
            let lace=1.-smoothstep(0.01,0.16,abs(arc));
            base*=1.+(0.14*cell.y-0.14*lace)*(1.-smoothstep(2.6,5.3,r));
            base+=vec3f(0.017,0.10,0.13)*pow(1.-abs(dot(n,view)),2.);
            gloss=53.;spec=0.36;
        }
    }else if(kind==23u){
        let pearl=noise(o.p.xz*32.+(o.p.y+c.eye.w*1.7)*6.);
        base=mix(base,c.sky.rgb+0.15,0.29+0.3*pearl);
        gloss=96.;spec=0.88;
    }else if(kind==13u){
        let radial=length(o.local.xz);
        let silk=noise(vec2f(radial*56.,o.local.y*18.));
        base*=0.84+0.16*silk+0.14*noise(st*35.);
        gloss=46.;spec=0.24;
        if(emission>0.6){
            base=mix(base,vec3f(1.,0.74,0.22),0.38);
        }
        if(emission>0.6 && o.local.y>2.){
            // Preserve the ridges on sunlit gills under the large caps.
            let fold=smoothstep(0.76,0.98,emission);
            let edge=smoothstep(0.3,1.,abs(n.y));
            let patina=0.82+0.17*silk;
            base=mix(vec3f(0.77,0.26,0.115),vec3f(1.,0.76,0.23),fold*0.68+edge*0.32)*patina;
        }
    }else if(kind==14u || kind==15u){
        // A fine grain along the petal and a warmer, translucent edge.
        let leaf=kind==15u || (base.g>base.r && base.g>base.b);
        n=faceForward(n,-view,n);
        let local=vec2f(o.local.x+0.58*o.local.z,o.local.y);
        let veins=noise(vec2f((local.x+0.23*local.y)*370.,local.y*53.));
        let grain=noise(local*57.)+veins-1.;
        let rim=pow(1.-saturate(dot(view,n)),2.);
        base*=1.+grain*0.135;
        if(leaf){
            base*=vec3f(0.91,1.08,1.09);
            base=mix(base,base.g*vec3f(0.27,0.91,1.04),0.57*mushroom);
            spec=0.24;
            gloss=37.;
            transmission=0.62;
            base+=vec3f(0.15,0.17,0.056)*rim;
            occ=0.74+0.25*smoothstep(-0.15,0.22,o.local.y);
        }else{
            let pink=smoothstep(0.,0.38,base.r-base.b);
            base=mix(base,vec3f(1.,0.82,0.75),pink*(0.10+0.29*rim));
            base+=vec3f(0.1,0.065,0.08)*rim;
            occ=0.85+0.24*smoothstep(-0.04,0.09,o.local.z);
            transmission=0.7;
            spec=0.13;
            gloss=26.;
        }
    }
 }
 let facing=clamp(dot(sun,n),0.,1.);
 let backlit=max(0.,dot(-n,sun))*transmission;
 let thin=select(0.,0.11,foliage);
 let ambient=mix(vec3f(0.65,0.76,0.96),vec3f(0.62,0.71,1.09),atmosphere);
 let bounce=ambient*(0.94+0.1*n.y)+vec3f(0.11,0.064,0.012)*max(-n.y,0.);
 let warmth=vec3f(1.,0.84,0.52);
 let sheen=spec*pow(max(0.,dot(n,half_v)),gloss);
 var lit=base*occ*(bounce+warmth*sunlight*(1.07*facing+0.89*backlit+thin));
 lit+=warmth*(sunlight*sheen+0.064*backlit);
 if(kind==8u){
    let edge=pow(1.-saturate(dot(n,view)),2.65);
    lit=base*(vec3f(0.89,0.85,0.88)+0.16*n.y+sunlight*facing*warmth*0.42)*occ;
    lit+=warmth*edge*(0.19+0.39*facing)+sheen*sunlight;
 }
 if(kind==2u || kind==15u || (foliage && kind!=4u && kind!=5u)){
    let sunlit_tip=smoothstep(1.47,3.8,o.p.y)*sunlight;
    let cool=vec3f(0.74,0.99,1.19)*lit+vec3f(0.003,0.023,0.063);
    lit=mix(cool,lit+vec3f(0.1,0.062,0.013),sunlit_tip);
 }
 if(kind>=32u && kind<=47u){
    lit=animal_light(kind,o.uv,o.tint.rgb,n,view,sun,sunlight,abs(dx)+abs(dy));
 }
 if(kind==48u){
    // Cylindrical highlights travel along the curved shaft, independently
    // of the camera-facing ribbon used for antialiased pixel coverage.
    let along=dot(normalize(o.local),half_v);
    let gloss_band=pow(saturate(1.-along*along),16.);
    lit=animal_light(44u,o.uv,o.tint.rgb,n,view,sun,sunlight,abs(dx)+abs(dy));
    lit+=warmth*gloss_band*sunlight*(0.022+0.065*o.uv.y);
 }
 if(c.wave.w>0.){
    let delta=length(o.p.xz-c.wave.xy)+o.p.y*0.6-c.wave.z;
    let pulse=exp(-0.88*delta*delta)*c.wave.w;
    let veins=noise(o.p.xz*3.1+o.p.y*0.76);
    lit+=vec3f(1.,0.58,0.13)*pulse*(0.1+0.88*pow(1.-abs(veins-0.5),16.));
 }
 // The glass and gills shed warm light onto adjacent surfaces.
 var lamp_light=0.;
 for(var i=0u;i<6u;i++){
    let lamp=c.lamps[i];
    let to_lamp=lamp.xyz-o.p;
    let dist2=dot(to_lamp,to_lamp);
    if(dist2<lamp.w*lamp.w){
        let delta=to_lamp*inverseSqrt(max(0.0001,dist2));
        let falloff=1.-sqrt(dist2)/lamp.w;
        let diffuse=saturate(0.31+dot(n,delta)*0.69);
        lamp_light+=falloff*falloff*(0.15+1.23*diffuse);
    }
 }
 lit+=vec3f(1.,0.54,0.15)*lamp_light*(0.17+0.68*base)*select(1.,0.34,kind==13u);
 let beam=pow(max(0.,dot(ray/r,sun)),10.);
 lit=mix(lit,base*1.22,saturate(emission));
 lit+=warmth*(beam*0.15+emission*emission*0.11);
 // Forward scattering is strongest in sunlit gaps between the hedges.
 if(textureDimensions(shadow_map).x>1024u && r>1.){
    let taps=10-i32(5.*c.quality.y);
    let gap=ray/f32(taps);
    var p=c.eye.xyz+gap*(0.5+0.26*(hash(o.clip.xy)-0.5));
    var shaft=0.;
    for(var i=0;i<taps;i++){
        let lp=c.light*vec4f(p,1.);
        let uv=lp.xy*vec2f(0.5,-0.5)+0.5;
        shaft+=textureSampleCompareLevel(shadow_map,shadows,uv,lp.z);
        p+=gap;
    }
    lit+=warmth*(0.011+0.023*beam)*shaft*(10./f32(taps))*smoothstep(0.6,7.,r);
 }

 let mist=smoothstep(0.07,1.,r/c.sun.w);
 let air=1.-exp(-0.027*max(0.,r-2.));
 lit=mix(lit,mix(vec3f(0.44,0.74,0.84),vec3f(0.76,0.62,0.95),atmosphere),air);
 lit=mix(lit,c.haze.rgb,mist);
 lit=mix(lit,vec3f(1.,0.88,0.54),0.16*c.sky.w);
 // Roll off the highlights on white fur and the lantern glass before storage.
 let highlight=max(lit-0.8,vec3f(0.));
 lit=min(lit,vec3f(0.8))+0.2*(1.-exp(-5.*highlight));
 // The compositor uses the spare alpha channel as a smooth distance field.
 return vec4f(lit,r/(r+5.));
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
 let cloud=noise(plane*1.7)*0.42+noise(plane*4.4)*0.32+noise(plane*9.)*0.156+noise(plane*21.)*0.074+noise(plane*45.)*0.03;
 var s=mix(c.haze.rgb,c.sky.rgb,smoothstep(-0.09,0.46,d.y));
 let vapor=mix(vec3f(0.74,0.83,0.97),vec3f(1.,0.97,0.89),smoothstep(0.58,0.79,cloud));
 s=mix(s,vapor,smoothstep(0.52,0.72,cloud)*smoothstep(0.,0.34,d.y));
 s+=vec3f(1.,0.85,0.51)*(0.32*pow(sun,16.)+pow(sun,560.));
 return vec4f(s,1.);
}
