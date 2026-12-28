// SPDX-License-Identifier: AGPL-3.0-or-later
// Surface numbers match gpu/fauna.rs. Comb coordinates come from the bind
// pose. The derivatives here are measured before any material branches.
fn animal_light(kind:u32, uv:vec2f, pigment:vec3f, normal:vec3f, view:vec3f,
                sun:vec3f, sunlight:f32, footprint:vec2f) -> vec3f {
    let n=faceForward(normal,-view,normal);
    let facing=saturate(dot(n,sun));
    let rim=pow(1.-saturate(dot(n,view)),2.);
    let spec=saturate(dot(normalize(sun+view),n));
    let gold=vec3f(1.,0.74,0.42);
    let sky=vec3f(0.65,0.84,1.);
    let bounce=vec3f(0.82,0.78,0.82)+0.145*n.y;
    var base=pigment;
    var lustre=vec3f(0.);
    if(kind==39u || kind==45u){
        // The amber iris catches light along its lower edge. The cornea
        // reflects a sky band in addition to the modelled catchlights.
        let reflection=reflect(-view,n);
        let glint=smoothstep(0.23,0.32,reflection.y)*(1.-smoothstep(0.32,0.94,reflection.y));
        if(kind==45u){
            let iris=1.-smoothstep(0.78,0.98,length(uv));
            let spokes=noise(vec2f(atan2(uv.x,uv.y)*11.,length(uv)*1.6));
            let amber=vec3f(0.62,0.29,0.043)*saturate(0.54-uv.y);
            base=(base*0.67+amber*(0.62+0.38*spokes))*(0.45+iris*0.55);
        }
        lustre=sky*(0.17*glint+0.13*rim)+vec3f(0.67)*pow(spec,112.);
    }else if(kind==43u){
        // Moist skin. Fine pores fade first, broad mottling survives.
        let flecks=noise(uv*52.);
        let pores=(noise(uv*193.)-0.5)*(1.-smoothstep(0.002,0.009,footprint.x));
        let dark=smoothstep(0.61,0.83,flecks+pores*0.16);
        base*=vec3f(1.,1.02,0.99)-vec3f(0.34,0.15,0.12)*dark+0.14*pores;
        lustre=sky*(0.21*rim+0.42*pow(spec,46.)+0.46*pow(spec,138.));
    }else if(kind==40u){
        let velvet=noise(uv*234.);
        base*=0.86+velvet*0.21;
        lustre=sky*0.09*rim+vec3f(0.19)*pow(spec,34.);
    }else if(kind==41u || kind==32u){
        lustre=gold*0.19*pow(spec,41.);
    }else if(kind==42u){
        // A central shaft with two ranks of angled barbs.
        let rib=1.-smoothstep(0.015,0.12+footprint.x*0.3,abs(uv.x));
        let barb=noise(vec2f(uv.x*1.6,(uv.y-abs(uv.x)*0.14)*51.));
        base*=0.92+0.26*rib+0.2*(barb-0.5)*(1.-smoothstep(0.005,0.025,footprint.y));
        lustre=gold*0.21*rim+sky*0.09*pow(spec,16.);
    }else if(kind==44u){
        // Tapered strands carry their own tip and root tones. Integrate
        // the secondary fibres once their on-screen spacing gets too fine.
        let threads=noise(vec2f(uv.x*2.7,uv.y*0.86));
        base*=1.+(threads-0.5)*0.1*(1.-smoothstep(0.15,0.61,footprint.x));
        lustre=gold*rim*(0.13+uv.y*0.14+0.19*facing);
    }else{
        let brush=kind==35u;
        let down=kind==46u || kind==34u;
        let direction=select(0.,2.35*uv.x*uv.y,kind==36u);
        let bend=(noise(uv*vec2f(16.,10.))-0.5)*select(0.005,0.011,brush);
        let comb=uv.x+direction+bend;
        let lengthwise=uv.y*select(1.,0.52,brush);
        let pitch=select(1.,1.4,down);
        let middle=noise(vec2f(comb*171.,lengthwise*23.)*pitch);
        let tip=noise(vec2f(comb*483.,lengthwise*66.)*pitch);
        let dx=footprint.x*pitch;
        let strands=(middle-0.5)*0.106*(1.-smoothstep(0.0035,0.009,dx));
        let fibres=(tip-0.5)*0.21*(1.-smoothstep(0.0013,0.0038,dx));
        base*=1.+(strands+fibres)*select(1.,0.7,down);
        let soft=0.129+0.21*facing+0.13*sunlight;
        lustre=gold*rim*soft*(1.+strands);
        if(kind==38u){
            let through=saturate(dot(-sun,normal));
            lustre+=vec3f(0.31,0.09,0.04)*(0.31+through*sunlight);
        }
    }
    return base*(bounce+sunlight*facing*gold*0.52)+lustre;
}
