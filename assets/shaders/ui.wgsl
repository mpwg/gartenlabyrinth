// SPDX-License-Identifier: AGPL-3.0-or-later
@group(0) @binding(0) var background:texture_2d<f32>;
@group(0) @binding(1) var glyphs:texture_2d<f32>;
@group(0) @binding(2) var bilinear:sampler;
struct V{
 @builtin(position) pos:vec4f,@location(0) uv:vec2f,@location(1) rgba:vec4f,@location(2) shape:vec4f
}
@vertex fn vert(@location(0) xy:vec2f,@location(1) uv:vec2f,@location(2) rgba:vec4f,@location(3) shape:vec4f)->V{
 return V(vec4f(xy,0.,1.),uv,rgba,shape);
}
@fragment fn color(v:V)->@location(0) vec4f{
 var rgb=v.rgba.rgb;
 var a=v.rgba.w;
 let radius=v.shape.z;
 let q=abs(v.uv-0.5)*v.shape.xy-v.shape.xy*0.5+radius;
 let distance=length(max(q,vec2f(0.)))+min(max(q.x,q.y),0.)-radius;
 let tex=textureSampleLevel(background,bilinear,v.uv,0.).rgb;
 let mask=textureSampleLevel(glyphs,bilinear,v.uv,0.).r;
 if(radius < -1.5){
 let st=v.pos.xy/v.shape.xy;
 let vignette=1.-0.27*dot(st-0.5,st-0.5);
 rgb=tex*vignette;
 if(radius > -2.5){
 let shade=1.-smoothstep(0.12,0.59,st.x);
 rgb=mix(rgb,vec3f(0.019,0.107,0.071),0.83*shade);
 }
 }else if(radius<0.){a*=mask;}
 else{a*=1.-smoothstep(-0.65,0.65,distance);}
 return vec4f(pow(max(rgb,vec3f(0.)),vec3f(2.2)),a);
}
