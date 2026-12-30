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
fn halo(uv:vec2f,delta:vec2f)->vec3f{
 let tap=textureSampleLevel(background,bilinear,uv+delta,0.).rgb;
 let amount=smoothstep(0.63,0.99,dot(tap,vec3f(0.52,0.4,0.08)));
 return tap*amount;
}
// Focus on the play space in front of the visitor. A depth test at each
// sample keeps distant colour from bleeding onto the silhouettes of guides.
fn lens(uv:vec2f,delta:vec2f,center:vec4f)->vec3f{
 let far=smoothstep(0.43,0.69,center.a);
 // Keep a guide's muzzle and hair tips in focus at arm's length.
 let near=1.-smoothstep(0.022,0.155,center.a);
 let radius=1.95*far+2.7*near;
 var average=center.rgb;
 var weight=1.;
 if(radius>0.15 && f32(textureDimensions(background).x)>800.){
    for(var i=0;i<10;i++){
        let a=f32(i)*2.399963;
        let off=delta*vec2f(cos(a),sin(a))*radius*sqrt((f32(i)+1.)*0.10);
        let tap=textureSampleLevel(background,bilinear,uv+off,0.);
        let w=smoothstep(-0.104,-0.025,tap.a-center.a)*(1.+tap.r*tap.r);
        average+=tap.rgb*w;
        weight+=w;
    }
 }
 return average/weight;
}
@fragment fn color(v:V)->@location(0) vec4f{
 var rgb=v.rgba.rgb;
 var a=v.rgba.w;
 let radius=v.shape.z;
 let q=abs(v.uv-0.5)*v.shape.xy-v.shape.xy*0.5+radius;
 let distance=length(max(q,vec2f(0.)))+min(max(q.x,q.y),0.)-radius;
 let tex=textureSampleLevel(background,bilinear,v.uv,0.);
 let mask=textureSampleLevel(glyphs,bilinear,v.uv,0.).r;
 if(radius < -1.5){
 let st=v.pos.xy/v.shape.xy;
 let vignette=1.-0.36*dot(st-0.5,st-0.5);
 rgb=tex.rgb*vignette;
 if(radius > -2.5){
 let shade=1.-smoothstep(0.12,0.59,st.x);
 rgb=mix(rgb,vec3f(0.019,0.107,0.071),0.83*shade);
 }else{
 let pixel=vec2f(v.shape.y/v.shape.x,1.)/800.;
 rgb=lens(v.uv,pixel,tex);
 let step=pixel*4.;
 var bloom=vec3f(0.);
 let samples=select(6,12,f32(textureDimensions(background).x)>v.shape.x*0.8);
 for(var i=0;i<samples;i++){
    let angle=f32(i)*2.399963;
    bloom+=halo(v.uv,step*vec2f(cos(angle),sin(angle))*(0.32+0.47*f32(i)));
 }
 rgb+=vec3f(1.,0.845,0.61)*bloom*(0.37/f32(samples))*(1.-0.79*rgb);
 rgb=rgb*(1.07-0.062*rgb)+vec3f(0.002,0.011,0.031)*(1.-rgb);
 rgb*=vignette;
 }
 }else if(radius<0.){a*=mask;}
 else{a*=1.-smoothstep(-0.65,0.65,distance);}
 return vec4f(pow(max(rgb,vec3f(0.)),vec3f(2.2)),a);
}
