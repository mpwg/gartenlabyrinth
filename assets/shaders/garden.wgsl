// SPDX-License-Identifier: AGPL-3.0-or-later
struct Camera {
 vp:mat4x4f, inv:mat4x4f, light:mat4x4f,
 eye:vec4f, sun:vec4f, sky:vec4f, haze:vec4f, dirt:vec4f, blade:vec4f,
}
@group(0) @binding(0) var<uniform> c: Camera;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadows: sampler_comparison;
struct In {
 @location(0) p:vec3f, @location(1) n:vec3f, @location(2) paint:vec4f,
 @location(3) origin:vec4f, @location(4) turn:vec4f
}
struct Out {
 @builtin(position) clip:vec4f, @location(0) p:vec3f, @location(1) n:vec3f,
 @location(2) tint:vec4f, @location(3) uv:vec3f
}
fn spin(p:vec3f,cs:vec2f)->vec3f{
 return vec3f(p.x*cs.x-p.z*cs.y,p.y,p.z*cs.x+p.x*cs.y);
}
fn world(v:In)->vec3f{
 var p=v.origin.xyz+spin(v.p*v.origin.w,v.turn.xy);
 if(v.paint.g>v.paint.r && v.paint.a>=0.0){
  let sway=sin(c.eye.w*1.63+dot(p.xz,vec2f(1.3,1.05)))+0.33*sin(p.z*3.4+c.eye.w*2.7);
  p.x+=sway*min(0.029,max(0.,v.p.y)*0.024);
 }
 return p;
}
@vertex fn shadow_vertex(v:In)->@builtin(position) vec4f{
 return c.light*vec4f(world(v),1.);
}
@vertex fn model(v:In)->Out{
 var o:Out;
 o.p=world(v);
 o.clip=c.vp*vec4f(o.p,1.);
 o.n=spin(v.n,v.turn.xy);
 o.tint=vec4f(v.paint.rgb*v.turn.z,v.paint.w);
 o.uv=vec3f(v.p.xz,v.turn.w);
 return o;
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
// Small leaves on a staggered lattice, projected in world space so they remain
// attached to the hedge when the eye turns. The mesh supplies the silhouette.
fn leaves(st:vec2f)->f32{
 let p=st+vec2f(0.5*floor(st.y),0.);
 let seed=hash(floor(p));
 let local=fract(p)-0.5;
 let side=select(-1.,1.,seed>0.5);
 let uv=vec2f(local.x+local.y*0.49*side,local.y-local.x*0.49*side);
 let shape=abs(uv.x)*2.65+uv.y*uv.y*4.3;
 let leaf=1.-smoothstep(0.76,1.,shape);
 let vein=1.-smoothstep(0.,0.04,abs(uv.x));
 let ridge=0.1*smoothstep(-0.02,0.02,uv.x);
 return leaf*(0.46*seed-0.18+ridge+0.12*vein+uv.y*0.2);
}
fn sunlit(p:vec3f,n:vec3f)->f32{
 let pos=c.light*vec4f(p+n*c.blade.w,1.);
 let uv=pos.xy*vec2f(0.5,-0.5)+0.5;
 let depth=pos.z-0.0007;
 let lit=textureSampleCompareLevel(shadow_map,shadows,uv,depth);
 let fade=smoothstep(0.84,1.,max(abs(pos.x),abs(pos.y)));
 return mix(lit,1.,fade);
}
@fragment fn paint(o:Out)->@location(0) vec4f{
 let ray=o.p-c.eye.xyz;
 let r=length(ray);
 let n=normalize(o.n);
 let sun=c.sun.xyz;
 let direct=max(0.,dot(n,sun));
 let canopy=o.p.xz-o.p.y*sun.xz/sun.y+c.eye.w*0.015;
 let spot=noise(canopy*2.7)*0.63+noise(canopy*7.)*0.37;
 let light=sunlit(o.p,n)*(0.59+0.41*smoothstep(0.25,0.56,spot));
 let night=c.haze.w;
 var base=o.tint.rgb;
 let ground=o.tint.w<0.;
 var ao=1.;
 if(ground){
  let p=o.p.xz;
  let dust=hash(floor(p*95.));
  let patchiness=noise(p*2.7);
  let edge=smoothstep(0.32,0.5,max(abs(o.uv.x),abs(o.uv.y))+patchiness*0.05);
  let grit=mix(noise(p*23.),dust,0.6);
  base=mix(c.dirt.rgb,c.blade.rgb,edge*0.34+0.24*smoothstep(0.56,0.8,patchiness));
  base*=0.915+0.16*grit+0.09*noise(p*6.);
  ao=1.-0.1*edge;
 }else{
  let axes=o.p.xz+o.p.y*vec2f(0.68,0.71);
  ao=0.63+0.37*smoothstep(0.,0.82,o.p.y);
  if(base.g>base.r && o.tint.w==0.){
   let st=vec2f(o.p.x+o.p.z,o.p.y+(o.p.x-o.p.z)*0.16);
   let detail=leaves(st*vec2f(6.7,5.4))+leaves(st*vec2f(5.3,4.7)+0.4)*0.7;
   let fade=1.-smoothstep(5.,12.,r);
   base*=0.89+noise(axes*14.)*0.19+detail*fade;
   base+=vec3f(0.05,0.056,0.008)*max(detail,0.)*fade;
  }
 }
 let diffuse=mix(vec3f(0.71,0.78,0.88),vec3f(0.54,0.63,0.91),night)*(0.85+0.16*n.y);
 let key=mix(vec3f(0.56,0.47,0.27),vec3f(0.27,0.26,0.43),night);
 let rim=pow(clamp(1.+dot(n,ray/r),0.,1.),3.)*0.095;
 var col=base*ao*(diffuse+key*direct*light)+rim*light*key;
 col=mix(col,o.tint.rgb*1.20,saturate(o.tint.w));
 col+=vec3f(1.,0.69,0.21)*pow(max(0.,dot(ray/r,sun)),8.)*0.15;
 let fog=smoothstep(0.15,0.99,r/c.sun.w);
 col=mix(col,c.haze.rgb,fog);
 col=mix(col,vec3f(1.,0.82,0.38),0.23*c.sky.w);
 return vec4f(col,1.);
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
 let cloud=noise(plane*1.5)*0.6+noise(plane*3.4)*0.3+noise(plane*9.)*0.1;
 var s=mix(c.haze.rgb,c.sky.rgb,smoothstep(-0.02,0.62,d.y));
 s+=smoothstep(0.55,0.8,cloud)*vec3f(0.5,0.42,0.3)*smoothstep(0.,0.42,d.y);
 s+=vec3f(1.,0.82,0.48)*(0.56*pow(sun,16.)+pow(sun,560.));
 return vec4f(s,1.);
}
