import { flightRenderer, releaseFlightScene } from './flight-renderer';
import * as THREE from 'three';
import { WorldFrameMotion, REPAINTED_FOG_START, REPAINTED_SPRITE_RANGE, admitsLandscapeSprite, admitsReflection, admitsSprite, assetBytes, buildShadowSprite, mapScreenToHudPoint, orderReflectionRows, outdoorPainterRanks, reflectiveMaterial, interpolateWorldSprite, landscapeSpritePixelMode, applySourceProjection, sourceViewportRect, wrappedDelta, TmapPixelState, TmapDrawGate, type SourceViewportRect, type TmapPixels, type TmapDraw, type TerrainPlanes, type WorldAssetManifest, type WorldFrame, type WorldSprite } from './original-world-data';
import type { HudGeometryPlan } from './original-hud';
import { AssetProgressTracker, fetchBytesTracked, loadArtPack, loadVisualPack, packSpriteFrames, type ArtPack, type ArtRect } from './original-art-pack';
import { paintTerrain, paletteColors, smoothContours } from './local-repaint';
import { WindowLights, windowLightingGlsl } from './tribute/window-lights';
import { SHORE_DISTANCE_STEPS_PER_TILE, shoreDistances } from './tribute/shore-distance';
import { CAVE_FOG_DENSITY } from './tribute/atmosphere';
import { caveLightingGlsl, CaveDetails, CaveLightField, isCaveMushroom, isDemonPortal, isFireball,
  MAX_SPELL_LIGHTS, SpellLights, spellLightUniformsGlsl } from './tribute/world-lighting';
import { sourceMinimap, sourceSplitMap } from './original-split-map';

export interface SourceCamera { x: number; y: number; z: number; yaw: number; pitch: number; roll: number }
interface ImageFrame { x: number; y: number; width: number; height: number }
interface ImageRow { frames: ImageFrame[]; animated: boolean }
interface Chunk { mesh: THREE.Mesh; reflection: THREE.Mesh; roof?: THREE.Mesh; x: number; y: number }
interface SpriteRect { left: number; bottom: number; right: number; top: number; depth: number }
const UNIT = 64, CHUNK = 16, MAX_SPRITES = 4096;
const quad = new Float32Array([-.5, -.5, 0, .5, -.5, 0, -.5, .5, 0, .5, .5, 0]);
const indices = new Uint16Array([0, 1, 2, 2, 1, 3]);
const screenVertex = `precision highp float; in vec3 position; in vec2 uv; out vec2 screenUv;
  void main(){screenUv=uv; gl_Position=vec4(position.xy,0.,1.);}`;
function rawTexture(bytes: Uint8Array, width: number, height: number, format: THREE.PixelFormat = THREE.RedFormat): THREE.DataTexture {
  const texture = new THREE.DataTexture(bytes, width, height, format, THREE.UnsignedByteType);
  texture.minFilter = texture.magFilter = THREE.NearestFilter; texture.generateMipmaps = false;
  texture.colorSpace = THREE.NoColorSpace; texture.unpackAlignment = 1; texture.needsUpdate = true;
  return texture;
}
function colorTiles(bytes: Uint8Array, size: number, count: number, anisotropy: number): THREE.DataArrayTexture {
  const texture = new THREE.DataArrayTexture(bytes, size, size, count);
  texture.format = THREE.RGBAFormat;
  // Raw shaders composite in the same display RGB space as the native palette.
  texture.colorSpace = THREE.NoColorSpace;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.magFilter = THREE.LinearFilter;
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.generateMipmaps = true;
  texture.anisotropy = anisotropy;
  texture.needsUpdate = true;
  return texture;
}

// Average the mission's native shade response per channel. Row 32 is neutral.
// Day's ramp runs in the opposite direction to Night's and also changes hue.
function terrainShadeRamp(rgb: Uint8Array, shade: Uint8Array): THREE.DataTexture {
  const ramp = new Uint8Array(64 * 4);
  for (let channel = 0; channel < 3; channel++) {
    let base = 0;
    for (let i = 0; i < 256; i++) base += rgb[3 * i + channel]!;
    for (let row = 0; row < 64; row++) {
      let sum = 0;
      for (let i = 0; i < 256; i++) sum += rgb[3 * shade[256 * row + i]! + channel]!;
      ramp[4 * row + channel] = Math.min(255, Math.round(96 * sum / Math.max(1, base)));
    }
  }
  const texture = rawTexture(ramp, 64, 1, THREE.RGBAFormat);
  texture.magFilter = texture.minFilter = THREE.LinearFilter;
  return texture;
}

function neutralIndex(rgb: Uint8Array, gray: number): number {
  let best = 0, distance = Infinity;
  for (let i = 0; i < 256; i++) {
    const d = (rgb[i * 3]! - gray) ** 2 + (rgb[i * 3 + 1]! - gray) ** 2 + (rgb[i * 3 + 2]! - gray) ** 2;
    if (d < distance) { best = i; distance = d; }
  }
  return best;
}

function shader(vertexShader: string, fragmentShader: string, uniforms: Record<string, THREE.IUniform>, defines: Record<string, number> = {}): THREE.RawShaderMaterial {
  return new THREE.RawShaderMaterial({ glslVersion: THREE.GLSL3, vertexShader, fragmentShader, uniforms, defines,
    blending: THREE.NoBlending, toneMapped: false, side: THREE.DoubleSide });
}

// Continuous RGB extension of a native destination-dependent LUT row. Sampling
// two neutral inputs retains its tint and destination weight, including stacked HUD draws.
const paletteTransfer = `
  uniform sampler2D palette;
  uniform ivec2 neutralIndices;
  vec3 rgb(int index){return texelFetch(palette,ivec2(index,0),0).rgb;}
  vec3 transferRgb(vec3 dst, int low, int high){
    vec3 dark=rgb(neutralIndices.x), span=max(rgb(neutralIndices.y)-dark,vec3(.01));
    return mix(rgb(low),rgb(high),(dst-dark)/span);
  }`;

const colorSky = `
  uniform sampler2D skyTex, skyColorTex;
  #ifndef SPRITE_PALETTE
    uniform sampler2D palette;
  #endif
  uniform bool drawSky;
  uniform float clearIndex, yaw, pitchOffset, rollCos, rollSin, skySize, skyAspectScale;
  uniform vec2 viewSize;
  uniform vec4 moonScreen;
  vec3 skyAt(vec2 screen, bool mirror){
    #ifdef CAVE_LIGHTING
      return vec3(0.);
    #endif
    if(!drawSky)return texelFetch(palette,ivec2(int(clearIndex),0),0).rgb;
    vec2 delta=vec2((screen.x-.5)*skyAspectScale,(.5-screen.y)*viewSize.y/viewSize.x);
    vec2 uv=vec2(yaw/512.+dot(delta,vec2(rollCos,-rollSin)),
                 dot(delta,vec2(rollSin,rollCos))+pitchOffset/viewSize.x);
    if(mirror)uv.y=-uv.y;
    #ifdef COLOR_SKY
      vec3 sky = texture(skyColorTex,uv).rgb;
    #else
      int index=int(texelFetch(skyTex,ivec2(fract(uv)*skySize),0).r*255.+.5);
      vec3 sky = texelFetch(palette,ivec2(index,0),0).rgb;
    #endif
    #ifdef VOLCANIC_NIGHT
      float clouds = dot(sky,vec3(.2126,.7152,.0722));
      float horizon = exp(-32.*abs(uv.y-.018));
      #ifdef VOLCANIC_SKY
        vec3 cloudTint = vec3(.36,.37,.40);
      #else
        vec3 cloudTint = vec3(.11,.112,.123);
      #endif
      return vec3(.009,.010,.014) + clouds*cloudTint + horizon*vec3(.13,.023,.012);
    #elif defined(MOONLIT)
      vec2 deltaMoon=(screen-moonScreen.xy)*moonScreen.zw;
      if(mirror)deltaMoon.y=(screen.y+moonScreen.y-1.)*moonScreen.w;
      float bowl=length(deltaMoon);
      float cut=length(deltaMoon-vec2(-.52,.29));
      float aa=max(fwidth(bowl),.015);
      float crescent=(1.-smoothstep(1.-aa,1.+aa,bowl))*smoothstep(.86-aa,.86+aa,cut);
      return sky*vec3(.44,.48,.65)+vec3(.78,.90,1.)*(crescent+.07*exp(-1.8*bowl));
    #else
      return sky;
    #endif
  }`;

const terrainVertex = `precision highp float;
  uniform mat4 projectionMatrix, modelViewMatrix, modelMatrix; uniform vec2 eyeMap; uniform float turn;
  uniform sampler2D sineTable; uniform bool reflectedPass;
  in vec3 position; in vec2 uv; in float tile; in float shade; in vec3 sourceNode; in vec2 cell;
  out vec2 tileUv; flat out int tileId; flat out ivec2 terrainCell; out float brightness; flat out float flatBrightness;
  #ifdef TRUE_COLOR
    out vec3 worldPosition;
  #endif
  void main(){
    int sx=(int(turn)*64+int(sourceNode.x)*128)&2047, sy=(int(turn)*64+int(sourceNode.y)*128)&2047;
    float wave=texelFetch(sineTable,ivec2(sx,0),0).r*texelFetch(sineTable,ivec2(sy,0),0).r;
    vec3 p=position; float water=sourceNode.z;
    if(reflectedPass)p.y=floor((position.y*2.)*(floor(wave/16.)+32768.)/1024.)/64.;
    else p.y-=water*floor(wave/1024.)/64.;
    vec4 world=modelMatrix*vec4(p,1.);
    #ifdef TRUE_COLOR
      worldPosition=world.xyz;
      // The fragment shader applies continuous fog against the actual sky.
      brightness=shade+(shade<56.?water*wave/8192.:0.);
    #else
      vec2 delta=(world.xz-eyeMap)*64.;
      float d=dot(delta,delta), fog=clamp((23658496.-d)/8912896.,0.,1.);
      brightness=(shade+.5+(shade<56.?water*wave/8192.:0.))*fog;
    #endif
    flatBrightness=brightness;
    tileUv=uv;tileId=int(tile+.5);terrainCell=ivec2(cell); gl_Position=projectionMatrix*modelViewMatrix*vec4(p,1.);
  }`;
const repaintedTerrain = `
  uniform sampler2DArray albedoTiles, normalTiles, emissiveTiles;
  uniform sampler2D shadeRamp, coastalDistance;
  uniform sampler2DArray nativeTiles;
  uniform vec3 cameraPosition, lightDirection, lightColor;
  uniform vec4 skyViewport;
  uniform float turn;
  in vec3 worldPosition;
  ${colorSky}
  #ifdef CAVE_LIGHTING
    ${spellLightUniformsGlsl}
    ${caveLightingGlsl}
  #endif
  #ifdef WINDOW_LIGHTS
    ${windowLightingGlsl}
  #endif

  // Smooth periodic value noise and its analytic gradient in one evaluation.
  // The lattice wraps at the map boundary (1024 world units at 32 cells/unit).
  vec3 grit(vec2 p){
    uvec2 i=uvec2(ivec2(floor(p)) & 32767);
    uvec4 x=uvec4(i.x,i.x+1u,i.x,i.x+1u) & 32767u;
    uvec4 y=uvec4(i.y,i.y,i.y+1u,i.y+1u) & 32767u;
    uvec4 h=x*1597334677u ^ y*3812015801u;
    h=(h ^ (h >> 16u))*2246822519u;
    vec4 v=vec4(h >> 16u)*(2./65535.)-1.;
    vec2 f=fract(p), s=f*f*(3.-2.*f);
    float a=mix(v.x,v.y,s.x), b=mix(v.z,v.w,s.x);
    return vec3(mix(a,b,s.y),6.*f*(1.-f)*vec2(mix(v.y-v.x,v.w-v.z,s.y),b-a));
  }

  vec3 paintedSurface(float light){
    // Classify the coastline with the retail mask, independent of the repainted palette.
    ivec2 maskUv=clamp(ivec2(tileUv*32.),ivec2(0),ivec2(31));
    bool water=!roofPass && (tileId==0 || (texelFetch(waterMask,ivec2(tileId,0),0).r>.5 &&
      texelFetch(nativeTiles,ivec3(maskUv,tileId),0).r < 11.5/255.));
    vec2 inset=.5/vec2(textureSize(albedoTiles,0).xy);
    vec2 sampleUv=water ? worldPosition.xz*.125 : clamp(tileUv,inset,1.-inset);
    vec3 coord=vec3(sampleUv,water ? 0. : float(tileId));
    vec2 ux=water ? dFdx(worldPosition.xz)*.125 : dFdx(tileUv);
    vec2 uy=water ? dFdy(worldPosition.xz)*.125 : dFdy(tileUv);
    vec3 color=textureGrad(albedoTiles,coord,ux,uy).rgb;
    vec3 p=worldPosition;
    if(reflectedPass){
      p.y=-p.y;
      // A flat, partly wet shore cell must not reflect its own water texels.
      if(water || p.y < .035)discard;
    }
    vec3 dx=dFdx(p), dy=dFdy(p);
    vec3 n=normalize(cross(dx,dy));
    if((n.y<0.) != roofPass)n=-n;
    vec3 surfaceN=n;
    #ifdef NORMAL_TILES
      // Follow all eight rotations/reflections of the source, including top-down V.
      float handed=sign(ux.x*uy.y-uy.x*ux.y);
      vec3 tangent=normalize((dx*uy.y-dy*ux.y)*handed);
      vec3 bitangent=cross(n,tangent);
      bitangent*=sign(dot(bitangent,(dy*ux.x-dx*uy.x)*handed));
      vec3 mapped=textureGrad(normalTiles,coord,ux,uy).rgb*2.-1.;
      n=normalize(tangent*mapped.x+bitangent*mapped.y+n*max(.05,mapped.z));
    #endif
    vec3 toEye=cameraPosition-worldPosition;
    float dist=length(toEye);
    vec2 grainUv=(p.xz+p.y*vec2(.375,.625))*32.;
    vec2 footprint=fwidth(grainUv);
    float width=max(footprint.x,footprint.y);
    float nearWeight=(1.-smoothstep(2.5,22.,dist))*(1.-smoothstep(.4,1.,width));
    if(nearWeight>0.){
      vec3 grain=.68*grit(grainUv)+.32*(1.-smoothstep(.2,.5,width))*grit(grainUv*2.);
      color*=1.+.08*nearWeight*grain.x;
      n=normalize(n+.025*nearWeight*vec3(grain.y,0.,grain.z));
    }
    vec3 view = toEye / max(dist,.001);
    vec3 emission = vec3(0.);
    #ifdef EMISSIVE_TILES
      emission = textureGrad(emissiveTiles,coord,ux,uy).rgb;
    #endif
    #ifdef CAVE_LIGHTING
      float inland = texture(lavaShore,p.xz/1024.).g * tileToWorld;
      float wet = caveWetness(inland, p.y);
      if (water && p.y < .60) {
        vec2 shore = texture(lavaShore,p.xz/1024.).rg;
        vec3 lava = moltenLava(p.xz,(shore.r-shore.g)*tileToWorld*.25);
        return mix(vec3(2.,2.,4.)/255.,lava,moltenTransmittance(dist*${CAVE_FOG_DENSITY}))
          + caveSpells(p,n,surfaceN,view,vec3(.34,.093,.028),1.)*caveTransmittance(dist*${CAVE_FOG_DENSITY});
      } else {
        color = caveAmbientLight(color) + emission + lavaBounce(p,n,surfaceN,color,inland) + carpetGlow(toEye,n,color)
          + caveSpells(p,n,surfaceN,view,color,wet);
      }
      return mix(vec3(2.,2.,4.)/255.,color,caveTransmittance(dist*${CAVE_FOG_DENSITY}));
    #endif
    vec3 nativeLight=texture(shadeRamp,vec2((clamp(light,0.,63.)+.5)/64.,.5)).rgb*(255./96.);
    if(water){
      // Open sea has a continuous wave field; source cell slopes still shape the shore.
      color=mix(textureLod(albedoTiles,vec3(.5,.5,0.),8.).rgb,color,.32);
      n=normalize(mix(vec3(0.,1.,0.),n,.22));
      nativeLight=mix(vec3(.92),nativeLight,.35);
    }
    color*=nativeLight*(vec3(.74)+.38*lightColor*max(dot(n,roofPass ? vec3(lightDirection.x,-lightDirection.y,lightDirection.z) : lightDirection),0.));
    #ifdef VOLCANIC_NIGHT
      color = mix(vec3(dot(color,vec3(.2126,.7152,.0722)))*vec3(.81,.88,1.),color,.23)*.60;
      float wet = max(float(water),1.-smoothstep(.2,2.8,p.y));
      color += lightColor * (.06+.16*wet)*pow(max(dot(n,normalize(view+lightDirection)),0.),mix(28.,76.,wet));
    #elif defined(MOONLIT)
      color *= vec3(.70,.78,1.02);
      #ifdef EMISSIVE_TILES
        color += smoothstep(.007,.14,textureLod(emissiveTiles,coord,4.).r)*vec3(.12,.048,.010);
      #endif
    #elif defined(COASTAL_DAY)
      if (water) {
        vec2 shore = texture(coastalDistance,p.xz/1024.).rg;
        float depth = (shore.r-shore.g)*${255 / SHORE_DISTANCE_STEPS_PER_TILE};
        float shelf = 1.-smoothstep(.1,5.5,depth);
        color = mix(vec3(.033,.105,.22),vec3(.067,.36,.35),shelf) * (.77+.7*dot(color,vec3(.2126,.7152,.0722)));
      }
    #endif
    color += emission;
    if(!reflectedPass && reflections && water){
        float phase=turn*(6.2831853/32.);
        vec2 crest=vec2(dot(p.xz,vec2(1.42,.63)),dot(p.xz,vec2(-.71,1.17)))+phase;
        // Band-limit the reflected highlights as several wave crests approach one pixel.
        vec2 ripples=sin(crest)*(1.-smoothstep(vec2(.45),vec2(2.6),fwidth(crest)));
        vec3 waveNormal=normalize(n+vec3(ripples.x,0.,ripples.y)*.07);
        // The native sine table is sampled on a square lattice. Its face normals
        // turn into a checkerboard in the grazing-angle Fresnel term.
        float fresnel=pow(1.-clamp(view.y,0.,1.),3.);
        ivec2 offset=ivec2(round(ripples*vec2(3.,2.)));
        ivec2 pixelAt=clamp(ivec2(gl_FragCoord.xy)+offset,ivec2(0),textureSize(reflectedWorld,0)-1);
        vec4 reflected=texelFetch(reflectedWorld,pixelAt,0);
        vec3 reflection=reflected.a>.5 ? reflected.rgb :
          skyAt((gl_FragCoord.xy-skyViewport.xy)*skyViewport.zw + .002*ripples,true);
        color=mix(color,reflection,.18+.48*fresnel);
        color+=.18*lightColor*pow(max(dot(waveNormal,normalize(view+lightDirection)),0.),72.);
    }
    #ifdef WINDOW_LIGHTS
      color += windowSpill(p,n,normalize(cameraPosition-p),float(water)) * (water ? vec3(1.) : color);
    #endif
    float fog=smoothstep(${REPAINTED_FOG_START}.,${REPAINTED_SPRITE_RANGE}.,length(toEye.xz));
    if(fog>0.)color=mix(color,skyAt((gl_FragCoord.xy-skyViewport.xy)*skyViewport.zw,reflectedPass),fog);
    return color;
  }`;

const terrainFragment = `precision highp float; precision highp int; precision highp sampler2DArray;
  uniform sampler2DArray tiles; uniform float tileSize; uniform sampler2D shadeLut, blendLut, reflectedWorld, waterMask, painterRanks;
  uniform bool reflections, reflectedPass, flatShading, admitOutdoor, roofPass;
  in vec2 tileUv; flat in int tileId; flat in ivec2 terrainCell; in float brightness; flat in float flatBrightness; out vec4 pixel;
  #ifdef TRUE_COLOR
    ${repaintedTerrain}
  #endif
  void main(){
    vec4 admission=texelFetch(painterRanks,terrainCell,0);
    if(admitOutdoor&&admission.a==0.)discard;
    float light=flatShading?flatBrightness:brightness;
    if(reflectedPass){vec3 r=floor(admission.rgb*255.+.5);
      float rank=dot(r,vec3(1.,256.,65536.)); if(rank==0.)discard;
      gl_FragDepth=1.-rank/1048576.;} else gl_FragDepth=gl_FragCoord.z;
    #ifdef TRUE_COLOR
    pixel=vec4(paintedSurface(light),1.);
    #else
    ivec2 p=clamp(ivec2(floor(tileUv*tileSize)),ivec2(0),ivec2(int(tileSize)-1));
    int source=int(texelFetch(tiles,ivec3(p,tileId),0).r*255.+.5);
    int row=int(mod(floor(light),256.)); if(row<0)row+=256;
    int shaded=int(texelFetch(shadeLut,ivec2(source,row),0).r*255.+.5);
    if(!reflectedPass && reflections && texelFetch(waterMask,ivec2(tileId,0),0).r>.5 && source<12){
      int prior=int(texelFetch(reflectedWorld,ivec2(gl_FragCoord.xy),0).r*255.+.5);
      shaded=int(texelFetch(blendLut,ivec2(shaded,prior),0).r*255.+.5);
    }
    pixel=vec4(float(shaded)/255.,0.,0.,1.);
    #endif
  }`;
const spriteVertex = `precision highp float;
  uniform mat4 projectionMatrix, viewMatrix; uniform bool reflectedPass;
  in vec3 position; in vec3 center; in vec2 spriteSize; in vec4 imageRect; in vec4 operation; in float painterRank; in float artwork;
  out vec2 imageUv; flat out vec4 rect; flat out vec3 op; flat out float rank; flat out float useArtwork;
  #ifdef TRUE_COLOR
    out vec3 spritePosition;
  #endif
  #if defined(CAVE_LIGHTING) || defined(VOLCANIC_NIGHT)
    flat out float effects;
  #endif
  void main(){
    vec4 eye=viewMatrix*vec4(center,1.); eye.xy+=(position.xy+vec2(0.,reflectedPass?-.5:.5))*spriteSize;
    gl_Position=projectionMatrix*eye; imageUv=vec2(position.x+.5,.5-position.y);
    if(operation.w>.5) imageUv.x=1.-imageUv.x; if(reflectedPass)imageUv.y=1.-imageUv.y;
    rect=imageRect; op=operation.xyz; rank=painterRank; useArtwork=artwork;
    #ifdef TRUE_COLOR
      spritePosition=center+transpose(mat3(viewMatrix))*vec3((position.xy+vec2(0.,.5))*spriteSize,0.);
    #endif
    #if defined(CAVE_LIGHTING) || defined(VOLCANIC_NIGHT)
      effects=floor(artwork/2.);
      useArtwork=mod(artwork,2.);
    #endif
  }`;
const spriteFragment = `precision highp float; precision highp int;
  uniform sampler2D atlas, artAtlas, shadeLut, blendLut, destination; uniform vec2 resolution; uniform bool reflectedPass;
  in vec2 imageUv; flat in vec4 rect; flat in vec3 op; flat in float rank; flat in float useArtwork; out vec4 pixel;
  #ifdef TRUE_COLOR
    in vec3 spritePosition;
    uniform vec3 cameraPosition;
    uniform vec4 skyViewport;
    #define SPRITE_PALETTE 1
    ${paletteTransfer}
    ${colorSky}
  #endif
  #ifdef CAVE_LIGHTING
    ${spellLightUniformsGlsl}
    ${caveLightingGlsl}
  #endif
  #if defined(CAVE_LIGHTING) || defined(VOLCANIC_NIGHT)
    flat in float effects;
  #endif
  int shade(int offset,int source){return int(texelFetch(shadeLut,ivec2(source,(offset>>8)&255),0).r*255.+.5);}
  int blend(int high,int low){return int(texelFetch(blendLut,ivec2(low,high),0).r*255.+.5);}
  int spriteIndex(int mode,int source,int target,int owner,int brightness){
    int value=source;
    if(mode==2||mode==6)value=blend(source,target);
    else if(mode==3||mode==7)value=blend(target,source);
    else if(mode==4)value=blend(owner,source);
    else if(mode==5)value=blend(source,owner);
    else if(mode==8)value=shade(brightness,target);
    if(mode==1||mode==6||mode==7)value=shade(brightness,value);
    return value;
  }
  void main(){
    ivec2 p=ivec2(rect.xy)+clamp(ivec2(floor(imageUv*rect.zw)),ivec2(0),ivec2(rect.zw)-1);
    int source=int((useArtwork>.5?texelFetch(artAtlas,p,0):texelFetch(atlas,p,0)).r*255.+.5); if(source==0)discard;
    int mode=int(op.x+.5), brightness=int(op.y+.5), owner=int(op.z+.5);
    bool usesDestination=mode==2||mode==3||mode==6||mode==7||mode==8;
    gl_FragDepth=reflectedPass?1.-rank/1048576.:gl_FragCoord.z;
    #ifdef TRUE_COLOR
    vec3 toEye = cameraPosition-spritePosition;
    float horizon = reflectedPass ? 0. : smoothstep(${REPAINTED_FOG_START}.,${REPAINTED_SPRITE_RANGE}.,length(toEye.xz));
    #ifdef CAVE_LIGHTING
      float distanceToEye=length(toEye);
      if (mod(effects,2.)>.5) {
        vec3 flame = rgb(source);
        float core = smoothstep(.03,.75,max(flame.r,flame.g));
        pixel=vec4(mix(vec3(.68,.08,.007),vec3(1.,.86,.45),core)*exp(-pow(distanceToEye*${CAVE_FOG_DENSITY}*.52,2.))*(1.-horizon),1.);
        return;
      }
    #endif
    if(usesDestination){
      vec3 dest=texelFetch(destination,ivec2(gl_FragCoord.xy),0).rgb;
      int low=spriteIndex(mode,source,neutralIndices.x,owner,brightness);
      int high=spriteIndex(mode,source,neutralIndices.y,owner,brightness);
      pixel=vec4(mix(transferRgb(dest,low,high),dest,horizon),1.);
    }else{
      vec3 color=rgb(spriteIndex(mode,source,0,owner,brightness));
      #ifdef CAVE_LIGHTING
        vec3 view=toEye/max(distanceToEye,.001);
        vec3 cardNormal=normalize(vec3(view.x,0.,view.z)+vec3(.0001,0.,0.));
        vec3 n=normalize(cardNormal+cross(vec3(0.,1.,0.),cardNormal)*(imageUv.x-.5)*1.35+vec3(0.,.5-imageUv.y,0.));
        float inland=texture(lavaShore,spritePosition.xz/1024.).g*tileToWorld;
        vec3 albedo=color;
        color=caveAmbientLight(albedo)+lavaBounce(spritePosition,n,cardNormal,albedo,inland)+carpetGlow(toEye,n,albedo)
          +caveSpells(spritePosition,n,cardNormal,view,albedo,caveWetness(inland,spritePosition.y));
        if(effects>=2.)color+=mushroomEmission(albedo,1.-imageUv.y);
        color=mix(vec3(2.,2.,4.)/255.,color,caveTransmittance(distanceToEye*${CAVE_FOG_DENSITY}));
      #endif
      #ifdef VOLCANIC_NIGHT
        if (effects >= 4.) {
          ivec2 edge = clamp(p+ivec2(-1,1),ivec2(rect.xy),ivec2(rect.xy+rect.zw)-1);
          float rim=1.-step(.001,(useArtwork>.5 ? texelFetch(artAtlas,edge,0) : texelFetch(atlas,edge,0)).r);
          color+=vec3(.23,.055,.012)*rim*(.26+.74*smoothstep(.10,.70,imageUv.y));
        }
      #endif
      #ifdef CAVE_LIGHTING
        color=mix(color,vec3(2.,2.,4.)/255.,horizon);
      #else
        if(horizon>0.)color=mix(color,skyAt((gl_FragCoord.xy-skyViewport.xy)*skyViewport.zw,false),horizon);
      #endif
      pixel=vec4(color,1.);
    }
    #else
    int target=usesDestination?int(texelFetch(destination,ivec2(gl_FragCoord.xy),0).r*255.+.5):0;
    int value=spriteIndex(mode,source,target,owner,brightness);
    pixel=vec4(float(value)/255.,0.,0.,1.);
    #endif
  }`;

/** Actual local geometry renderer. It never downloads a rendered world image. */
export class OriginalWorldRenderer {
  readonly gpu: string;
  onError: (error: unknown) => void = error => console.error(error);
  onTmapDraw: (draw: TmapDraw) => void = () => {};
  onDrawRate?: (fps: number, simHz: number) => void;
  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private readonly opaqueSpriteScene = new THREE.Scene();
  private readonly skyScene = new THREE.Scene();
  private readonly reflectionScene = new THREE.Scene();
  private readonly blendScene = new THREE.Scene();
  private readonly finalScene = new THREE.Scene();
  private readonly moonPoint = new THREE.Vector3();
  private readonly camera = new THREE.PerspectiveCamera(60, 4 / 3, .15, 128);
  private readonly screenCamera = new THREE.Camera();
  private readonly paletteBytes = new Uint8Array(1024);
  private readonly palette = rawTexture(this.paletteBytes, 256, 1, THREE.RGBAFormat);
  private readonly hudBytes = new Uint8Array(640 * 480 * 2);
  private readonly hud = rawTexture(this.hudBytes, 640, 480, THREE.RGFormat);
  private transferCapacity = 1;
  private transferBytes = new Uint8Array(256);
  private transfer = rawTexture(this.transferBytes, 256, 1);
  private readonly trueColor: boolean;
  private readonly target: THREE.WebGLRenderTarget;
  private readonly reflectionTarget: THREE.WebGLRenderTarget;
  private readonly painterBytes = new Uint8Array(65536 * 4);
  private readonly painterRanks = rawTexture(this.painterBytes, 256, 256, THREE.RGBAFormat);
  private readonly actorRanks = new Uint32Array(65536);
  private snapshot = new THREE.FramebufferTexture(1, 1);
  private readonly images = new Map<number, ImageRow>();
  private readonly atlas: THREE.DataTexture;
  private readonly artFrames = new Map<number, ArtRect[]>();
  private readonly sourceFrames = new Map<number, Uint8Array[]>();
  private readonly activeArtFrame = new Map<number, number>();
  private readonly tmapPixels: TmapPixelState;
  private readonly tmapDrawGate = new TmapDrawGate();
  private readonly frustum = new THREE.Frustum();
  private readonly viewProjection = new THREE.Matrix4();
  private readonly spriteBounds = new THREE.Sphere(new THREE.Vector3(), 1);
  private readonly eyePoint = new THREE.Vector3();
  private readonly copyBox = new THREE.Box2();
  private readonly unavailable: Set<number>;
  private readonly roofMaterial: THREE.RawShaderMaterial;
  private readonly terrainMaterial: THREE.RawShaderMaterial;
  private readonly reflectionTerrainMaterial: THREE.RawShaderMaterial;
  private readonly spriteMaterial: THREE.RawShaderMaterial;
  private readonly blendMaterial: THREE.RawShaderMaterial;
  private readonly skyMaterial: THREE.RawShaderMaterial;
  private readonly finalMaterial: THREE.RawShaderMaterial;
  private readonly sprites: THREE.Mesh<THREE.InstancedBufferGeometry, THREE.RawShaderMaterial>;
  private readonly blendSprite: THREE.Mesh<THREE.InstancedBufferGeometry, THREE.RawShaderMaterial>;
  private readonly reflectionSprites: THREE.Mesh<THREE.InstancedBufferGeometry, THREE.RawShaderMaterial>;
  private chunks: Chunk[] = [];
  private planes: TerrainPlanes | null = null;
  private frame: WorldFrame | null = null;
  private readonly motion = new WorldFrameMotion();
  private sourceCamera: SourceCamera | null = null;
  private arrival = 0; private simIntervals: number[] = [];
  private fov = 256; private mapOpen = false; private playing = false; private reflections = false; private flatShading = false; private skyEnabled = true; private shadowsEnabled = true; private viewportSize = 40;
  private readonly hasSky: boolean; private readonly keyColor1: number;
  private width = 0; private height = 0; private dirty = true; private raf = 0; private lastDraw = 0;
  private resolutionScale: 'auto' | number = 'auto';
  private frameTimes: number[] = []; private samplesAt = 0; private framesDrawn = 0; private spriteCount = 0;
  private draws = 0; private triangles = 0; private blendCopies = 0; private rebuiltChunks = 0;
  private readonly shadeBytes: Uint8Array; private readonly mapColors: Uint8Array;
  private readonly mapSine: DataView;
  private readonly mapDivider: number;
  private readonly mapType: number;
  private readonly cave: boolean;
  private readonly spellLights?: SpellLights;
  private readonly caveLighting?: CaveLightField;
  private readonly caveDetails?: CaveDetails;
  private readonly windowLights?: WindowLights;
  private readonly shoreMask?: Uint8Array;
  private readonly shoreTexture?: THREE.DataTexture;

  static async load(canvas: HTMLCanvasElement, base = '/original-api', mode?: 'upscaled' | 'repainted',
    sources?: { pack?: boolean; legacy?: boolean; local?: boolean }, tracker?: AssetProgressTracker, localBlob?: ArrayBuffer, localManifest?: ArrayBuffer): Promise<OriginalWorldRenderer> {
    tracker?.setStage('Downloading world geometry…');
    const [manifestResponse, blob] = await Promise.all([
      localManifest ? new Response(localManifest) : fetch(base + '/world-assets/manifest', { signal: AbortSignal.timeout(15000) }),
      localBlob ? new Uint8Array(localBlob) : fetchBytesTracked(base + '/world-assets/blob', AbortSignal.timeout(60000), tracker),
    ]);
    if (!manifestResponse.ok) throw new Error('Original world assets unavailable');
    const manifest = await manifestResponse.json() as WorldAssetManifest;
    const context = mode ? canvas.getContext('webgl2') : null;
    const maxTextureSize = context ? context.getParameter(context.MAX_TEXTURE_SIZE) as number : 4096;
    let art = mode && sources?.pack !== false ? await loadVisualPack(manifest, blob, maxTextureSize, tracker) : undefined;
    if (!art && mode && sources?.legacy) art = await loadArtPack(mode);
    if (!art && mode === 'repainted' && sources?.local) {
      tracker?.setStage('Preparing colors and textures from your game files…');
      const terrain = assetBytes(blob, manifest.terrain.indices, 152 * 1024);
      const rgb = assetBytes(blob, manifest.palette.rgb8, 768);
      const rows = manifest.tmaps.flatMap(({selector, width, height, frames}) =>
        frames.map((range, ordinal) => ({
          selector, ordinal, width: width * 2, height: height * 2, x: 0, y: 0,
          data: smoothContours(assetBytes(blob, range, width * height), width, height),
        })));
      art = {
        tileSize: 32, terrain, terrainPbr: paintTerrain(terrain, rgb),
        skyPbr: manifest.sky ? { size: 256, albedoRgba: paletteColors(assetBytes(blob, manifest.sky, 65536), rgb) } : undefined,
        ...packSpriteFrames(rows, 2, manifest, maxTextureSize),
      };
    }
    tracker?.setStage('Initializing WebGL renderer…');
    const world = new OriginalWorldRenderer(canvas, manifest, blob, art);
    if (world.trueColor) {
      // The first native publication supplies the terrain mesh. Compile the four
      // raw programs now so linking does not interrupt that first flight frame.
      const materials = [world.terrainMaterial, world.spriteMaterial, world.skyMaterial, world.finalMaterial];
      await world.renderer.compileAsync(new THREE.Mesh(world.sprites.geometry, materials), world.camera, world.scene);
    }
    return world;
  }
  private constructor(private readonly canvas: HTMLCanvasElement, manifest: WorldAssetManifest, blob: Uint8Array, art?: ArtPack) {
    if (manifest.schema !== 'mc-original-world-assets/v1' || manifest.bytes !== blob.length ||
      manifest.terrain.width !== 32 || manifest.terrain.height !== 32 || manifest.terrain.count !== 152 || manifest.terrain.uv_groups.length !== 8)
      throw new Error('Unsupported Original source world assets');
    this.manifest = manifest;
    const pbr = art?.terrainPbr;
    this.trueColor = !!pbr;
    if (pbr) this.camera.far = 240;
    const defines: Record<string, number> = {};
    if (pbr) {
      defines.TRUE_COLOR = 1;
      if (pbr.normalHeightRgba) defines.NORMAL_TILES = 1;
      if (pbr.emissiveRgba) defines.EMISSIVE_TILES = 1;
      if (art?.skyPbr) defines.COLOR_SKY = 1;
    }
    this.target = new THREE.WebGLRenderTarget(1, 1, {
      format: this.trueColor ? THREE.RGBAFormat : THREE.RedFormat,
      minFilter: THREE.NearestFilter, magFilter: THREE.NearestFilter,
      depthBuffer: true, stencilBuffer: false, colorSpace: THREE.NoColorSpace,
    });
    this.reflectionTarget = this.target.clone();
    this.snapshot.format = this.target.texture.format;
    this.unavailable = new Set(manifest.unavailable_selectors);
    this.shadeBytes = assetBytes(blob, manifest.palette.shade_lut, 65536);
    this.mapColors = assetBytes(blob, manifest.terrain.map_colors, 256);
    const sine = assetBytes(blob, manifest.terrain.sine, 2048 * 4);
    this.mapSine = new DataView(sine.buffer, sine.byteOffset, sine.byteLength);
    const sineValues = Float32Array.from({length: 2048}, (_, i) => this.mapSine.getInt32(i * 4, true) >> 8);
    const sineTable = new THREE.DataTexture(sineValues, 2048, 1, THREE.RedFormat, THREE.FloatType);
    sineTable.minFilter = sineTable.magFilter = THREE.NearestFilter; sineTable.generateMipmaps = false; sineTable.needsUpdate = true;
    this.mapDivider = assetBytes(blob, manifest.palette.clrn, 4096)[0]!;
    this.mapType = manifest.map_type;
    this.cave = manifest.map_type === 2;
    if (pbr && this.cave) {
      defines.CAVE_LIGHTING = 1;
      this.spellLights = new SpellLights();
      this.caveLighting = new CaveLightField();
      this.caveDetails = new CaveDetails(this.scene, this.caveLighting);
    }
    if (pbr && (this.cave || this.mapType === 0)) {
      if (!this.cave) defines.COASTAL_DAY = 1;
      this.shoreMask = new Uint8Array(256 * 256);
      const shore = rawTexture(new Uint8Array(256 * 256 * 2), 256, 256, THREE.RGFormat);
      shore.wrapS = shore.wrapT = THREE.RepeatWrapping;
      shore.minFilter = shore.magFilter = THREE.LinearFilter;
      this.shoreTexture = shore;
      if (this.caveLighting) this.caveLighting.uniforms.lavaShore.value = shore;
    }
    this.keyColor1 = Math.max(0, Math.min(255, manifest.key_color_1 ?? 0));
    const skyBytes = manifest.sky ? assetBytes(blob, manifest.sky, 65536) : new Uint8Array(65536);
    this.hasSky = Boolean(manifest.sky) && !this.cave;
    const skySize = this.hasSky ? (art?.sky?.size ?? 256) : 256;
    const skyTexture = rawTexture(this.hasSky && art?.sky ? art.sky.pixels : skyBytes, skySize, skySize);
    const skyPbr = pbr && art?.skyPbr;
    const skyColorTex = skyPbr ? rawTexture(skyPbr.albedoRgba, skyPbr.size, skyPbr.size, THREE.RGBAFormat) : null;
    if (skyColorTex) {
      skyColorTex.magFilter = THREE.LinearFilter;
      skyColorTex.minFilter = THREE.LinearMipmapLinearFilter;
      skyColorTex.generateMipmaps = true;
      skyColorTex.wrapS = skyColorTex.wrapT = THREE.RepeatWrapping;
    }
    const skyUniforms = { skyTex: { value: skyTexture }, skyColorTex: { value: skyColorTex }, palette: { value: this.palette },
      moonScreen: { value: new THREE.Vector4(-10,-10,1,1) },
      drawSky: { value: this.hasSky }, clearIndex: { value: this.keyColor1 }, skySize: { value: skySize },
      skyAspectScale: { value: 1 }, yaw: { value: 0 }, pitchOffset: { value: 0 }, rollCos: { value: 1 }, rollSin: { value: 0 },
      viewSize: { value: new THREE.Vector2(320, 200) } };
    const shade = rawTexture(this.shadeBytes, 256, 256), blend = rawTexture(assetBytes(blob, manifest.palette.blend_lut, 65536), 256, 256);
    const tileSize = art?.tileSize ?? 32;
    const tiles = new THREE.DataArrayTexture(art?.terrain ?? assetBytes(blob, manifest.terrain.indices, 152 * 1024), tileSize, tileSize, 152);
    tiles.format = THREE.RedFormat; tiles.type = THREE.UnsignedByteType; tiles.colorSpace = THREE.NoColorSpace;
    tiles.minFilter = tiles.magFilter = THREE.NearestFilter; tiles.generateMipmaps = false; tiles.needsUpdate = true;
    this.renderer = flightRenderer(canvas);
    this.renderer.toneMapping = THREE.NoToneMapping;
    this.renderer.info.autoReset = false;
    const gl = this.renderer.getContext(), debug = gl.getExtension('WEBGL_debug_renderer_info');
    this.gpu = debug ? String(gl.getParameter(debug.UNMASKED_RENDERER_WEBGL)) : String(gl.getParameter(gl.RENDERER));
    const waterMask = rawTexture(Uint8Array.from({length: 152}, (_, tile) => reflectiveMaterial(tile) ? 255 : 0), 152, 1);
    const terrainUniforms: Record<string, THREE.IUniform> = { tiles: { value: tiles }, tileSize: { value: tileSize }, shadeLut: { value: shade }, blendLut: { value: blend },
      reflectedWorld: { value: this.reflectionTarget.texture }, waterMask: { value: waterMask }, painterRanks: { value: this.painterRanks }, sineTable: { value: sineTable },
      turn: { value: 0 }, eyeMap: { value: new THREE.Vector2() }, reflections: { value: false }, reflectedPass: { value: false },
      roofPass: { value: false }, flatShading: { value: false }, admitOutdoor: { value: !pbr && !this.cave } };
    const neutralIndices = new THREE.Vector2();
    if (pbr) {
      const anisotropy = Math.min(8, this.renderer.capabilities.getMaxAnisotropy());
      // Upload and build the mip chains during loading, before the first flight frame.
      const upload = (bytes: Uint8Array) => {
        const texture = colorTiles(bytes, pbr.tileSize, pbr.tileCount, anisotropy);
        this.renderer.initTexture(texture);
        return texture;
      };
      const nativeTiles = new THREE.DataArrayTexture(assetBytes(blob, manifest.terrain.indices, 152 * 1024), 32, 32, 152);
      nativeTiles.format = THREE.RedFormat;
      nativeTiles.needsUpdate = true;
      terrainUniforms.nativeTiles = { value: nativeTiles };
      this.renderer.initTexture(tiles);
      this.renderer.initTexture(skyColorTex ?? skyTexture);
      const rgb = assetBytes(blob, manifest.palette.rgb8, 768);
      neutralIndices.set(neutralIndex(rgb, 24), neutralIndex(rgb, 200));
      // The bridge publishes Night and Fire Night as map type 1. PALF's
      // lifted black point distinguishes its ember light from PALN moonlight.
      const fireNight = this.mapType === 1 && rgb[0]! > 0;
      if (fireNight) {
        defines.VOLCANIC_NIGHT = 1;
        if (art?.fireNightSky) defines.VOLCANIC_SKY = 1;
      } else if (this.mapType === 1) {
        defines.MOONLIT = 1;
        if (pbr.emissiveRgba) {
          defines.WINDOW_LIGHTS = 1;
          this.windowLights = new WindowLights(pbr, manifest.terrain.uv_groups);
        }
      }
      const lightColor = this.cave ? new THREE.Vector3(.78, .43, .27)
        : fireNight ? new THREE.Vector3(1.12, .51, .30)
        : this.mapType === 1 ? new THREE.Vector3(.57, .76, 1.04) : new THREE.Vector3(1.12, 1.02, .88);
      Object.assign(terrainUniforms, skyUniforms, {
        coastalDistance: { value: this.shoreTexture ?? null },
        albedoTiles: { value: upload(pbr.albedoRgba) },
        normalTiles: { value: pbr.normalHeightRgba ? upload(pbr.normalHeightRgba) : null },
        emissiveTiles: { value: pbr.emissiveRgba ? upload(pbr.emissiveRgba) : null },
        lightDirection: { value: (defines.MOONLIT ? new THREE.Vector3(.978,.204,-.055)
          : new THREE.Vector3(-.45, this.cave || fireNight ? .35 : .7, .55)).normalize() },
        lightColor: { value: lightColor }, shadeRamp: { value: terrainShadeRamp(rgb, this.shadeBytes) },
        skyViewport: { value: new THREE.Vector4() }, cameraPosition: { value: this.camera.position },
        ...this.spellLights?.uniforms, ...this.caveLighting?.uniforms, ...this.windowLights?.uniforms,
      });
    }
    this.terrainMaterial = shader(terrainVertex, terrainFragment, terrainUniforms, defines);
    this.roofMaterial = shader(terrainVertex, terrainFragment, { ...terrainUniforms, roofPass: { value: true } }, defines);
    this.roofMaterial.side = THREE.FrontSide;
    this.reflectionTerrainMaterial = shader(terrainVertex, terrainFragment,
      { ...terrainUniforms, reflectedWorld: { value: waterMask }, reflectedPass: { value: true } }, defines);
    const atlas = this.makeAtlas(manifest, blob);
    this.atlas = atlas;
    if (art && (art.spriteWidth > this.renderer.capabilities.maxTextureSize || art.spriteHeight > this.renderer.capabilities.maxTextureSize))
      throw new Error('Artwork sprite atlas exceeds GPU texture limit');
    if (art) for (const row of manifest.tmaps) {
      const frames = art.selectors[String(row.selector)];
      if (!frames) continue;
      if (frames.length !== row.frames.length) throw new Error(`Artwork frame count differs for TMAP ${row.selector}`);
      this.artFrames.set(row.selector, frames);
      this.sourceFrames.set(row.selector, row.frames.map(range => assetBytes(blob, range, row.width * row.height)));
      this.activeArtFrame.set(row.selector, 0);
    }
    const artAtlas = art ? rawTexture(art.sprites, art.spriteWidth, art.spriteHeight) : atlas;
    if (pbr) {
      this.renderer.initTexture(atlas);
      this.renderer.initTexture(artAtlas);
    }
    this.tmapPixels = new TmapPixelState(manifest.tmaps.map(row => ({ selector: row.selector, pixels: assetBytes(blob, row.frames[0]!, row.width * row.height) })));
    const spriteUniforms = { ...(pbr ? { ...skyUniforms, skyViewport: terrainUniforms.skyViewport } : {}), atlas: { value: atlas }, artAtlas: { value: artAtlas }, shadeLut: { value: shade }, blendLut: { value: blend }, reflectedPass: { value: false },
      destination: { value: this.snapshot }, resolution: { value: new THREE.Vector2(1, 1) },
      palette: { value: this.palette }, neutralIndices: { value: neutralIndices },
      cameraPosition: { value: this.camera.position }, ...this.spellLights?.uniforms, ...this.caveLighting?.uniforms };
    this.spriteMaterial = shader(spriteVertex, spriteFragment, spriteUniforms, defines);
    this.blendMaterial = shader(spriteVertex, spriteFragment, spriteUniforms, defines); this.blendMaterial.depthWrite = false;
    this.sprites = new THREE.Mesh(this.spriteGeometry(MAX_SPRITES), this.spriteMaterial);
    this.blendSprite = new THREE.Mesh(this.spriteGeometry(MAX_SPRITES), this.blendMaterial);
    this.reflectionSprites = new THREE.Mesh(this.spriteGeometry(MAX_SPRITES), shader(spriteVertex, spriteFragment,
      { ...spriteUniforms, reflectedPass: { value: true } }, defines));
    this.sprites.frustumCulled = this.blendSprite.frustumCulled = this.reflectionSprites.frustumCulled = false;
    this.opaqueSpriteScene.add(this.sprites); this.blendScene.add(this.blendSprite);
    this.reflectionScene.add(this.reflectionSprites);
    this.skyMaterial = shader(screenVertex, `precision highp float;
      #ifdef TRUE_COLOR
      ${colorSky}
      in vec2 screenUv; out vec4 pixel;
      void main(){pixel=vec4(skyAt(screenUv,false),1.);}
      #else
      uniform sampler2D skyTex; uniform bool drawSky; uniform float clearIndex, yaw, pitchOffset, rollCos, rollSin, skySize, skyAspectScale; uniform vec2 viewSize;
      in vec2 screenUv; out vec4 pixel;
      void main(){
        if(!drawSky){pixel=vec4(clearIndex/255.,0.,0.,1.); return;}
        float col=(screenUv.x-.5)*viewSize.x*skyAspectScale+viewSize.x*.5, row=(1.-screenUv.y)*viewSize.y;
        float ox=viewSize.x*.5-rollSin*pitchOffset, oy=viewSize.y*.5-rollCos*pitchOffset;
        float dx=(col-ox)/viewSize.x, dy=(row-oy)/viewSize.x;
        int u=int(floor(mod(yaw*.5+(dx*rollCos-dy*rollSin)*256.,256.)*skySize/256.));
        int v=int(floor(mod((dy*rollCos+dx*rollSin)*256.,256.)*skySize/256.));
        pixel=vec4(texelFetch(skyTex,ivec2(u,v),0).r,0.,0.,1.);
      }
      #endif`, skyUniforms, defines);
    this.skyMaterial.depthTest = this.skyMaterial.depthWrite = false;
    this.skyScene.add(new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.skyMaterial));
    this.finalMaterial = shader(screenVertex, `precision highp float; precision highp int;
      uniform sampler2D worldColor, hud, hudTransfer; uniform vec2 viewport; uniform bool mapOpen, useTransfer;
      #ifdef TRUE_COLOR
      ${paletteTransfer}
      #else
      uniform sampler2D palette;
      #endif
      int hudIndex(int index,int row){return int(texelFetch(hudTransfer,ivec2(index,row),0).r*255.+.5);}
      in vec2 screenUv; out vec4 pixel;
      void main(){
        #ifdef TRUE_COLOR
        vec3 color=texture(worldColor,screenUv).rgb;
        #else
        int index=int(texture(worldColor,screenUv).r*255.+.5);
        #endif
        vec2 h;
        bool hudRegion=true;
        if(viewport.x*3.>viewport.y*4.){
          float hudWidth=viewport.y*4./3.;
          float hudLeft=(viewport.x-hudWidth)*.5;
          h=vec2((screenUv.x*viewport.x-hudLeft)*640./hudWidth,(1.-screenUv.y)*480.);
          hudRegion=h.x>=0.&&h.x<640.;
        } else {
          float logicalHeight=viewport.y*640./viewport.x;
          h=vec2(screenUv.x*640.,(1.-screenUv.y)*logicalHeight);
          if(mapOpen||logicalHeight<=480.){h.y=(1.-screenUv.y)*480.;}
          else if(h.y>=logicalHeight-120.)h.y+=480.-logicalHeight;
          else if(h.y>=360.)hudRegion=false;
        }
        if(hudRegion&&h.x>=0.&&h.x<640.&&h.y>=0.&&h.y<480.){
          vec2 overlay=texelFetch(hud,ivec2(h),0).rg;
          int value=int(overlay.r*255.+.5);
          int code=useTransfer ? value+256*int(overlay.g*255.+.5) : (overlay.g>.5 ? value+1 : 0);
          #ifdef TRUE_COLOR
          if(code>256)color=transferRgb(color,hudIndex(neutralIndices.x,code-257),hudIndex(neutralIndices.y,code-257));
          else if(code>0)color=rgb(code-1);
          #else
          if(code>256)index=hudIndex(index,code-257);
          else if(code>0)index=code-1;
          #endif
        }
        #ifdef TRUE_COLOR
        pixel=vec4(color,1.);
        #else
        pixel=vec4(texelFetch(palette,ivec2(index,0),0).rgb,1.);
        #endif
      }`, { worldColor: { value: this.target.texture }, palette: { value: this.palette }, hud: { value: this.hud }, hudTransfer: { value: this.transfer }, viewport: { value: new THREE.Vector2(640, 480) },
        neutralIndices: { value: neutralIndices }, mapOpen: { value: false }, useTransfer: { value: false } }, defines);
    this.finalMaterial.depthTest = this.finalMaterial.depthWrite = false;
    this.finalScene.add(new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.finalMaterial));
    this.queueFrame();
  }
  private readonly manifest: WorldAssetManifest;

  private makeAtlas(manifest: WorldAssetManifest, blob: Uint8Array): THREE.DataTexture {
    const width = Math.min(4096, this.renderer.capabilities.maxTextureSize);
    let x = 1, y = 1, line = 0;
    for (const row of manifest.tmaps) {
      if (row.width <= 0 || row.height <= 0 || row.width > width - 2 || row.height > 1024 || !row.frames.length) throw new Error('Invalid source sprite extent');
      const frames: ImageFrame[] = [];
      for (const bytes of row.frames) {
        assetBytes(blob, bytes, row.width * row.height);
        if (x + row.width + 1 > width) { x = 1; y += line + 2; line = 0; }
        frames.push({ x, y, width: row.width, height: row.height }); x += row.width + 2; line = Math.max(line, row.height);
      }
      this.images.set(row.selector, { frames, animated: row.animated });
    }
    let height = 1; while (height < y + line + 1) height *= 2;
    if (height > width) throw new Error('Source atlas exceeds bounded browser allocation');
    const pixels = new Uint8Array(width * height);
    for (const row of manifest.tmaps) row.frames.forEach((range, index) => {
      const frame = this.images.get(row.selector)!.frames[index]!, source = assetBytes(blob, range);
      for (let line = 0; line < row.height; line++) pixels.set(source.subarray(line * row.width, (line + 1) * row.width), (frame.y + line) * width + frame.x);
    });
    return rawTexture(pixels, width, height);
  }
  private spriteGeometry(capacity: number): THREE.InstancedBufferGeometry {
    const geometry = new THREE.InstancedBufferGeometry();
    geometry.setAttribute('position', new THREE.BufferAttribute(quad, 3)); geometry.setIndex(new THREE.BufferAttribute(indices, 1));
    for (const [key, size] of [['center', 3], ['spriteSize', 2], ['imageRect', 4], ['operation', 4], ['painterRank', 1], ['artwork', 1]] as const)
      geometry.setAttribute(key, new THREE.InstancedBufferAttribute(new Float32Array(capacity * size), size).setUsage(THREE.DynamicDrawUsage));
    geometry.instanceCount = 0; return geometry;
  }
  private chunkGeometry(x0: number, y0: number, planes: TerrainPlanes, roof = false): THREE.BufferGeometry {
    const positions: number[] = [], uv: number[] = [], tile: number[] = [], shade: number[] = [], nodes: number[] = [], cells: number[] = [];
    for (let y = y0; y < y0 + CHUNK; y++) for (let x = x0; x < x0 + CHUNK; x++) {
      const cell = y * 256 + x, group = this.manifest.terrain.uv_groups[(planes.angles[cell]! >> 4) & 7]!;
      const corners = [[x, y], [x + 1, y], [x, y + 1], [x + 1, y + 1]];
      const order = ((x + y) & 1) === 0 ? [0, 2, 3, 0, 3, 1] : [0, 2, 1, 1, 2, 3];
      if (roof && corners.every(([cx, cy]) => planes.angles[(cy! & 255) * 256 + (cx! & 255)]! & 8)) continue;
      const selector = roof ? 1 : planes.types[cell]!;
      if (selector >= this.manifest.terrain.count) throw new Error(`Source terrain tile ${selector} unavailable`);
      for (const i of roof ? order.reverse() : order) {
        const [cx, cy] = corners[i]!, at = (cy! & 255) * 256 + (cx! & 255), tc = group[i]!;
        positions.push((cx! - x0) * 4, (roof ? planes.secondary : planes.heights)[at]! / 2, (cy! - y0) * 4);
        // The shared groups use Unity's bottom-up V; source tile bytes are top-down.
        uv.push(tc[0]!, 1 - tc[1]!); tile.push(selector); shade.push(planes.shades[at]!);
        nodes.push(cx!, cy!, !roof && (planes.angles[at]! & 8) ? 1 : 0);
        cells.push(x, y);
      }
    }
    const g = new THREE.BufferGeometry();
    for (const [name, values, size] of [['position', positions, 3], ['uv', uv, 2], ['tile', tile, 1], ['shade', shade, 1], ['sourceNode', nodes, 3], ['cell', cells, 2]] as const)
      g.setAttribute(name, new THREE.Float32BufferAttribute(values, size));
    g.computeBoundingSphere(); return g;
  }
  updateTerrain(planes: TerrainPlanes): void {
    if (!this.planes) for (let y = 0; y < 256; y += CHUNK) for (let x = 0; x < 256; x += CHUNK) {
      const geometry = this.chunkGeometry(x, y, planes);
      const mesh = new THREE.Mesh(geometry, this.terrainMaterial), reflection = new THREE.Mesh(geometry, this.reflectionTerrainMaterial);
      reflection.scale.y = -1; this.scene.add(mesh); this.reflectionScene.add(reflection);
      let roof: THREE.Mesh | undefined;
      if (this.cave) {
        roof = new THREE.Mesh(this.chunkGeometry(x, y, planes, true), this.roofMaterial);
        this.scene.add(roof);
      }
      this.chunks.push({ mesh, reflection, roof, x, y });
    }
    else for (const chunk of this.chunks) {
      let changed = false;
      for (let y = chunk.y; y <= chunk.y + CHUNK && !changed; y++) for (let x = chunk.x; x <= chunk.x + CHUNK; x++) {
        const at = (y & 255) * 256 + (x & 255);
        if ((this.cave && planes.secondary[at] !== this.planes.secondary[at]) || planes.heights[at] !== this.planes.heights[at] || planes.types[at] !== this.planes.types[at] ||
          planes.shades[at] !== this.planes.shades[at] || planes.angles[at] !== this.planes.angles[at]) { changed = true; break; }
      }
      if (changed) {
        const prior = chunk.mesh.geometry;
        chunk.reflection.geometry = chunk.mesh.geometry = this.chunkGeometry(chunk.x, chunk.y, planes);
        prior.dispose(); this.rebuiltChunks++;
        if (chunk.roof) {
          chunk.roof.geometry.dispose();
          chunk.roof.geometry = this.chunkGeometry(chunk.x, chunk.y, planes, true);
        }
      }
    }
    this.caveLighting?.update(planes);
    if (this.shoreTexture && this.shoreMask) {
      const mask = this.shoreMask;
      let changed = !this.planes;
      for (let i = 0; i < mask.length; i++) {
        const wet = Number((!this.cave && !!(planes.angles[i]! & 8)) ||
          (planes.heights[i] === 0 && reflectiveMaterial(planes.types[i]!)));
        changed ||= wet !== mask[i];
        mask[i] = wet;
      }
      if (changed) {
        const shore = this.shoreTexture;
        shoreDistances(mask, 256, 256, shore.image.data as Uint8Array<ArrayBuffer>);
        shore.needsUpdate = true;
      }
    }
    this.planes = planes; this.dirty = true;
  }
  present(frame: WorldFrame, camera: SourceCamera, fov: number, hudIndices: Uint8Array, coverage: Uint8Array, mapOpen: boolean, playing: boolean, plan?: HudGeometryPlan, tmapPixels?: readonly TmapPixels[], reflections = false, flatShading = false, sky = true, viewportSize = 40, shadows = true): void {
    if (!this.planes) throw new Error('Native terrain must be installed before its world frame');
    this.tmapPixels.apply(tmapPixels, (selector, pixels) => {
      const frame = this.images.get(selector)!.frames[0]!;
      const sourceFrames = this.sourceFrames.get(selector);
      if (sourceFrames) this.activeArtFrame.set(selector, sourceFrames.findIndex(candidate => candidate.length === pixels.length && candidate.every((value, i) => value === pixels[i])));
      const source = new THREE.DataTexture(pixels, frame.width, frame.height, THREE.RedFormat, THREE.UnsignedByteType);
      this.renderer.copyTextureToTexture(source, this.atlas, null, new THREE.Vector2(frame.x, frame.y));
    });
    const now = performance.now();
    const sameEpoch = this.frame?.runtimeGeneration === frame.runtimeGeneration && this.frame.sessionGeneration === frame.sessionGeneration;
    if (!sameEpoch) this.simIntervals.length = 0;
    else if (playing && this.frame?.tick !== frame.tick) {
      const dt = now - this.arrival;
      if (dt >= 8 && dt <= 250) {
        this.simIntervals.push(dt);
        if (this.simIntervals.length > 120) this.simIntervals.shift();
      }
    }
    this.motion.observe(frame, camera, now, playing);
    this.sourceCamera = camera; this.frame = frame; this.fov = fov;
    this.arrival = now; this.mapOpen = mapOpen; this.playing = playing; this.reflections = reflections; this.flatShading = flatShading;
    this.skyEnabled = sky; this.shadowsEnabled = shadows;
    this.viewportSize = Number.isFinite(viewportSize) ? Math.max(16, Math.min(40, Math.trunc(viewportSize))) : 40;
    this.terrainMaterial.uniforms.flatShading!.value = flatShading;
    this.reflectionTerrainMaterial.uniforms.flatShading!.value = flatShading;
    for (let i = 0; i < 256; i++) { this.paletteBytes[i * 4] = frame.palette[i * 3]!; this.paletteBytes[i * 4 + 1] = frame.palette[i * 3 + 1]!;
      this.paletteBytes[i * 4 + 2] = frame.palette[i * 3 + 2]!; this.paletteBytes[i * 4 + 3] = 255; }
    if (plan) {
      if (plan.codes.length !== 640 * 480 || plan.rows.length !== plan.rowCount * 256 ||
          plan.rowCount > this.renderer.capabilities.maxTextureSize) throw new Error('Invalid Original HUD transfer table');
      if (plan.rowCount > this.transferCapacity) {
        this.transferCapacity = Math.min(this.renderer.capabilities.maxTextureSize, 2 ** Math.ceil(Math.log2(plan.rowCount)));
        this.transferBytes = new Uint8Array(256 * this.transferCapacity);
        this.transfer.dispose(); this.transfer = rawTexture(this.transferBytes, 256, this.transferCapacity);
        this.finalMaterial.uniforms.hudTransfer!.value = this.transfer;
      }
      this.transferBytes.set(plan.rows); this.transfer.needsUpdate = true;
      for (let i = 0; i < 640 * 480; i++) {
        const code = plan.codes[i]!; this.hudBytes[i * 2] = code & 255; this.hudBytes[i * 2 + 1] = code >> 8;
      }
    } else for (let i = 0; i < 640 * 480; i++) {
      this.hudBytes[i * 2] = hudIndices[i]!;
      this.hudBytes[i * 2 + 1] = mapOpen && i % 640 < 386 ? 255 : coverage[i]!;
    }
    this.finalMaterial.uniforms.useTransfer!.value = !!plan;
    this.palette.needsUpdate = this.hud.needsUpdate = true; this.dirty = true;
  }
  setPlaying(value: boolean): void { this.playing = value; this.lastDraw = 0; if (!value) this.dirty = true; }
  setResolutionScale(mode: 'auto' | number): void { this.resolutionScale = mode; this.resize(); }
  hudPoint(x: number, y: number): [number, number] {
    return mapScreenToHudPoint(x, y, this.canvas.getBoundingClientRect(), this.mapOpen);
  }
  /** Source split map at VGA1 scale 408. The narrow right viewport stays in Three.js. */
  fullMapTerrain(camera: SourceCamera): Uint8Array {
    if (!this.planes) throw new Error('Full map requires the published terrain planes');
    return sourceSplitMap(camera, this.planes, this.mapSine, this.shadeBytes, this.mapColors, this.mapDivider, this.cave);
  }
  minimap(camera: SourceCamera): number[] {
    if (!this.planes) return new Array<number>(4096).fill(0);
    return sourceMinimap(camera, this.planes, this.shadeBytes, this.mapColors);
  }
  private writeSprite(geometry: THREE.InstancedBufferGeometry, index: number, row: WorldSprite, eye: THREE.Vector3, reflected = false, heightScale = 1, interpT = 1): boolean {
    const { x: sx, y: sy, z: sz } = interpolateWorldSprite(row, this.motion.previousSprites.get(row.entity), interpT);
    const camera = { x: eye.x * UNIT, y: eye.z * UNIT, z: eye.y * UNIT, yaw: -this.camera.rotation.y * 1024 / Math.PI };
    if (reflected) {
      if (!admitsReflection({ ...row, x: sx, y: sy, z: sz }, camera, this.reflections && !this.cave)) return false;
    } else if (this.trueColor ? !admitsLandscapeSprite(row, camera, REPAINTED_SPRITE_RANGE, sx, sy)
      : !admitsSprite(row, camera, sx, sy)) return false;
    const rank = reflected ? this.actorRanks[(((Math.trunc(sy) >> 8) & 255) << 8) | ((Math.trunc(sx) >> 8) & 255)]! : 0;
    if (reflected && rank === 0) return false;
    const image = this.images.get(row.selector);
    if (!image) { if (this.unavailable.has(row.selector)) return false; throw new Error(`Unbound native TMAP ${row.selector}`); }
    if (row.pixelMode > 8) throw new Error(`Unsupported native sprite pixel mode ${row.pixelMode}`);
    // Native publishes the current selector-global pixels into this rectangle.
    const nativeRect = image.frames[0]!, artIndex = this.activeArtFrame.get(row.selector) ?? -1;
    const artRect = artIndex >= 0 ? this.artFrames.get(row.selector)?.[artIndex] : undefined;
    const rect = artRect ?? nativeRect, h = row.height / UNIT, drawnH = h * heightScale;
    const x = eye.x + wrappedDelta(sx / UNIT, eye.x), z = eye.z + wrappedDelta(sy / UNIT, eye.z);
    this.spriteBounds.center.set(x, reflected ? -sz / UNIT - drawnH / 2 : sz / UNIT + drawnH / 2, z);
    this.spriteBounds.radius = Math.hypot(h * nativeRect.width / nativeRect.height, drawnH) / 2;
    if (!this.frustum.intersectsSphere(this.spriteBounds)) return false;
    (geometry.getAttribute('center') as THREE.InstancedBufferAttribute).setXYZ(index, x, (reflected ? -sz : sz) / UNIT, z);
    (geometry.getAttribute('spriteSize') as THREE.InstancedBufferAttribute).setXY(index, h * nativeRect.width / nativeRect.height, drawnH);
    (geometry.getAttribute('imageRect') as THREE.InstancedBufferAttribute).setXYZW(index, rect.x, rect.y, rect.width, rect.height);
    const pixelMode = reflected ? 1 : this.trueColor ? landscapeSpritePixelMode(row.pixelMode) : row.pixelMode;
    (geometry.getAttribute('operation') as THREE.InstancedBufferAttribute).setXYZW(index, pixelMode, row.brightness, row.ownerColor, row.mirrored ? 1 : 0);
    (geometry.getAttribute('painterRank') as THREE.InstancedBufferAttribute).setX(index, rank + Math.min(row.drawOrder, 999));
    const effect = this.caveLighting ? 2 * Number(isFireball(row)) + 4 * Number(isCaveMushroom(row))
      : this.spriteMaterial.defines.VOLCANIC_NIGHT ? 8 * Number(isDemonPortal(row)) : 0;
    (geometry.getAttribute('artwork') as THREE.InstancedBufferAttribute).setX(index, Number(!!artRect) + effect);
    return true;
  }
  private upload(geometry: THREE.InstancedBufferGeometry): void {
    for (const name of ['center', 'spriteSize', 'imageRect', 'operation', 'painterRank', 'artwork']) {
      const attribute = geometry.getAttribute(name) as THREE.InstancedBufferAttribute;
      attribute.clearUpdateRanges();
      if (geometry.instanceCount) attribute.addUpdateRange(0, geometry.instanceCount * attribute.itemSize);
      attribute.needsUpdate = true;
    }
  }
  private projectedRect(vp: SourceViewportRect, index = 0): SpriteRect | null {
    const g = this.blendSprite.geometry, center = g.getAttribute('center'), size = g.getAttribute('spriteSize');
    const p = this.eyePoint.set(center.getX(index), center.getY(index), center.getZ(index)).applyMatrix4(this.camera.matrixWorldInverse);
    const depth = -p.z; if (depth <= 0) return null;
    const e = this.camera.projectionMatrix.elements;
    const x = vp.x + ((p.x * e[0]! / depth - e[8]!) * .5 + .5) * vp.width;
    const y = vp.y + ((p.y * e[5]! / depth - e[9]!) * .5 + .5) * vp.height;
    const w = size.getX(index) * e[0]! / depth * .5 * vp.width, h = size.getY(index) * e[5]! / depth * .5 * vp.height;
    const left = Math.max(vp.x, Math.floor(x - w / 2) - 1), right = Math.min(vp.x + vp.width, Math.ceil(x + w / 2) + 1);
    const bottom = Math.max(vp.y, Math.floor(y) - 1), top = Math.min(vp.y + vp.height, Math.ceil(y + h) + 1);
    return left < right && bottom < top ? { left, right, bottom, top, depth } : null;
  }
  private resize(): void {
    const rect = this.canvas.getBoundingClientRect();
    const scale = this.resolutionScale === 'auto' ? Math.min(devicePixelRatio || 1, 2) : Math.max(0.5, Math.min(2, this.resolutionScale));
    const width = Math.max(1, Math.round(rect.width * scale)), height = Math.max(1, Math.round(rect.height * scale));
    if (width === this.width && height === this.height) return;
    this.width = width; this.height = height; this.renderer.setSize(width, height, false); this.target.setSize(width, height); this.reflectionTarget.setSize(width, height);
    this.snapshot.dispose(); this.snapshot = new THREE.FramebufferTexture(width, height); this.snapshot.minFilter = this.snapshot.magFilter = THREE.NearestFilter;
    this.snapshot.format = this.target.texture.format;
    this.spriteMaterial.uniforms.destination!.value = this.blendMaterial.uniforms.destination!.value =
      this.reflectionSprites.material.uniforms.destination!.value = this.snapshot;
    this.finalMaterial.uniforms.viewport!.value.set(width, height); this.dirty = true;
  }
  dispose(): void {
    cancelAnimationFrame(this.raf);
    for (const scene of [this.scene, this.opaqueSpriteScene, this.skyScene, this.reflectionScene, this.blendScene, this.finalScene]) {
      scene.traverse(node => {
        if (node instanceof THREE.Mesh) node.geometry.dispose();
      });
    }
    for (const material of [this.roofMaterial, this.terrainMaterial, this.reflectionTerrainMaterial,
      this.spriteMaterial, this.blendMaterial, this.skyMaterial, this.finalMaterial, this.reflectionSprites.material]) {
      for (const uniform of Object.values(material.uniforms))
        if (uniform.value instanceof THREE.Texture) uniform.value.dispose();
      material.dispose();
    }
    this.target.dispose(); this.reflectionTarget.dispose(); this.snapshot.dispose();
    releaseFlightScene(this.renderer);
  }

  private queueFrame(): void {
    this.raf = requestAnimationFrame(time => {
      try { this.loop(time); }
      catch (error) { this.playing = false; this.dirty = false; this.onError(error); }
    });
  }
  private loop(now: number): void {
    this.queueFrame();
    this.renderFrame(now, false);
  }
  renderNow(): boolean {
    return this.renderFrame(performance.now(), true);
  }
  private firstFlight = true;
  private renderFrame(now: number, force: boolean): boolean {
    this.resize();
    if (!this.frame || !this.sourceCamera || (!force && !this.playing && !this.dirty)) return false;
    this.dirty = false;
    const to = this.sourceCamera;
    const t = this.playing ? this.motion.fraction(now) : 1;
    const { x, y, z, yaw, pitch, roll } = this.playing ? this.motion.camera(now) : to;
    this.camera.position.set(x / UNIT, z / UNIT, y / UNIT);
    const vp = sourceViewportRect(this.width, this.height, this.viewportSize, this.mapOpen);
    const vpAspect = vp.width / vp.height;
    applySourceProjection(this.camera, this.fov, yaw, pitch, roll, this.mapOpen, this.viewportSize, vpAspect, this.trueColor);
    this.frustum.setFromProjectionMatrix(this.viewProjection.multiplyMatrices(this.camera.projectionMatrix, this.camera.matrixWorldInverse));
    for (const chunk of this.chunks) {
      chunk.mesh.position.set(this.camera.position.x + wrappedDelta(chunk.x * 4 + CHUNK * 2, this.camera.position.x) - CHUNK * 2,
        0, this.camera.position.z + wrappedDelta(chunk.y * 4 + CHUNK * 2, this.camera.position.z) - CHUNK * 2);
      chunk.roof?.position.copy(chunk.mesh.position);
      chunk.reflection.position.copy(chunk.mesh.position);
      if (this.trueColor) {
        const distance = Math.hypot(chunk.mesh.position.x + CHUNK * 2 - this.camera.position.x,
          chunk.mesh.position.z + CHUNK * 2 - this.camera.position.z);
        chunk.mesh.visible = distance < REPAINTED_SPRITE_RANGE + Math.SQRT2 * CHUNK * 2;
        if (chunk.roof) chunk.roof.visible = chunk.mesh.visible;
        chunk.reflection.visible = distance < 82 + Math.SQRT2 * CHUNK * 2;
      }
    }
    if (this.caveLighting) {
      this.caveLighting.uniforms.lightingTime.value = now * .001;
      this.spellLights!.update(this.frame.sprites, this.motion.previousSprites, t, this.camera.position, true, MAX_SPELL_LIGHTS);
      this.caveDetails!.update(this.frame.sprites, this.planes!, this.camera.position, this.spellLights!);
    }
    this.windowLights?.update(this.planes!, this.camera.position);
    this.terrainMaterial.uniforms.eyeMap!.value.set(this.camera.position.x, this.camera.position.z);
    this.terrainMaterial.uniforms.turn!.value = Number(this.frame.tick % 2048n);
    const skyViewW = this.mapOpen ? 128 : Math.trunc((320 * this.viewportSize) / 40);
    const skyViewH = this.mapOpen ? 200 : Math.trunc((200 * this.viewportSize) / 40);
    const rollAngle = roll * Math.PI / 1024;
    const refAspect = this.mapOpen ? (4 / 3) * 0.4 : 4 / 3;
    this.skyMaterial.uniforms.drawSky!.value = this.skyEnabled && this.hasSky;
    this.skyMaterial.uniforms.clearIndex!.value = this.keyColor1;
    this.skyMaterial.uniforms.skyAspectScale!.value = vpAspect / refAspect;
    this.skyMaterial.uniforms.yaw!.value = yaw;
    this.skyMaterial.uniforms.pitchOffset!.value = this.trueColor ? pitch * skyViewW / 256 : (Math.trunc(pitch) * skyViewW) >> 8;
    this.skyMaterial.uniforms.rollCos!.value = Math.cos(rollAngle);
    this.skyMaterial.uniforms.rollSin!.value = Math.sin(rollAngle);
    this.skyMaterial.uniforms.viewSize!.value.set(skyViewW, skyViewH);
    if (this.trueColor) {
      this.terrainMaterial.uniforms.skyViewport!.value.set(vp.x, vp.y, 1 / vp.width, 1 / vp.height);
      if (this.skyMaterial.defines.MOONLIT) {
        const moon: THREE.Vector3 = this.terrainMaterial.uniforms.lightDirection!.value;
        this.moonPoint.copy(moon).transformDirection(this.camera.matrixWorldInverse);
        if (this.moonPoint.z < 0) {
          this.moonPoint.multiplyScalar(100).applyMatrix4(this.camera.projectionMatrix);
          this.skyMaterial.uniforms.moonScreen!.value.set(
            .5 + .5 * this.moonPoint.x, .5 + .5 * this.moonPoint.y, 44 * vpAspect, 44);
        } else {
          this.skyMaterial.uniforms.moonScreen!.value.set(-10,-10,44,44);
        }
      }
    }
    this.renderer.info.reset();
    let opaqueCount = 0; const shadows: WorldSprite[] = [], transparent: { row: WorldSprite; heightScale: number }[] = [], drawnTmaps = new Set<number>();
    const drawnArt: WorldSprite[] = [];
    const recordArt = (row: WorldSprite) => { if ((this.activeArtFrame.get(row.selector) ?? -1) >= 0) drawnArt.push(row); };
    const reflections = this.reflections && !this.cave && this.camera.position.y * UNIT < 4096;
    this.terrainMaterial.uniforms.reflections!.value = reflections;
    if (!this.cave) {
      outdoorPainterRanks({ x: this.camera.position.x * UNIT, y: this.camera.position.z * UNIT, yaw },
        this.mapSine, this.planes!.types, this.painterBytes, this.actorRanks);
      this.painterRanks.needsUpdate = true;
    }
    if (reflections) {
      const rows = orderReflectionRows(this.frame.sprites, { x: this.camera.position.x * UNIT,
        y: this.camera.position.z * UNIT, yaw: -this.camera.rotation.y * 1024 / Math.PI });
      let count = 0;
      for (const row of rows) if (this.writeSprite(this.reflectionSprites.geometry, count, row, this.camera.position, true, 1, t)) {
        count++; if (this.images.get(row.selector)?.animated) drawnTmaps.add(row.selector);
      }
      this.reflectionSprites.geometry.instanceCount = count; this.upload(this.reflectionSprites.geometry);
      this.renderer.setRenderTarget(this.reflectionTarget); this.renderer.setScissorTest(false); this.renderer.setClearColor(0x000000, this.trueColor ? 0 : 1); this.renderer.clear();
      this.renderer.setViewport(vp.x, vp.y, vp.width, vp.height);
      this.renderer.setScissor(vp.x, vp.y, vp.width, vp.height); this.renderer.setScissorTest(true);
      this.renderer.render(this.reflectionScene, this.camera);
    }
    for (const row of this.frame.sprites) {
      if ([2, 3, 6, 7, 8].includes(row.pixelMode)) { transparent.push({ row, heightScale: 1 }); continue; }
      if (this.writeSprite(this.sprites.geometry, opaqueCount, row, this.camera.position, false, 1, t)) {
        opaqueCount++; recordArt(row); if (this.images.get(row.selector)?.animated) drawnTmaps.add(row.selector);
        if (this.shadowsEnabled && this.planes) {
          const shadow = buildShadowSprite(row, this.planes, this.mapType);
          if (shadow) shadows.push(shadow);
        }
      }
    }
    this.sprites.geometry.instanceCount = opaqueCount; this.upload(this.sprites.geometry);
    this.renderer.setRenderTarget(this.target); this.renderer.setScissorTest(false); this.renderer.setClearColor(0x000000, 1); this.renderer.clear();
    this.renderer.setViewport(vp.x, vp.y, vp.width, vp.height);
    this.renderer.setScissor(vp.x, vp.y, vp.width, vp.height); this.renderer.setScissorTest(true);
    this.renderer.render(this.skyScene, this.screenCamera);
    // 1. Render terrain first so ground shadows shade terrain in a single GPU pass.
    this.renderer.render(this.scene, this.camera); this.blendCopies = 0;
    if (shadows.length) {
      let shadowCount = 0; this.copyBox.makeEmpty();
      for (const row of shadows) {
        if (!this.writeSprite(this.blendSprite.geometry, shadowCount, row, this.camera.position, false, 0.25, 1)) continue;
        const rect = this.projectedRect(vp, shadowCount);
        if (rect) {
          this.copyBox.min.x = Math.min(this.copyBox.min.x, rect.left); this.copyBox.min.y = Math.min(this.copyBox.min.y, rect.bottom);
          this.copyBox.max.x = Math.max(this.copyBox.max.x, rect.right); this.copyBox.max.y = Math.max(this.copyBox.max.y, rect.top);
          shadowCount++;
        }
      }
      if (shadowCount > 0 && !this.copyBox.isEmpty()) {
        this.blendSprite.geometry.instanceCount = shadowCount; this.upload(this.blendSprite.geometry);
        this.renderer.copyTextureToTexture(this.target.texture, this.snapshot, this.copyBox, this.copyBox.min);
        this.renderer.setRenderTarget(this.target);
        this.renderer.setViewport(vp.x, vp.y, vp.width, vp.height);
        this.renderer.setScissor(vp.x, vp.y, vp.width, vp.height); this.renderer.setScissorTest(true);
        this.renderer.render(this.blendScene, this.camera); this.blendCopies++;
      }
    }
    // 2. Render opaque sprites cleanly over terrain and shadows.
    this.renderer.render(this.opaqueSpriteScene, this.camera);
    const visible: { row: WorldSprite; heightScale: number; rect: SpriteRect; layer: number }[] = [];
    for (const item of transparent) {
      if (!this.writeSprite(this.blendSprite.geometry, 0, item.row, this.camera.position, false, item.heightScale, t)) continue;
      const rect = this.projectedRect(vp); if (rect) visible.push({ ...item, rect, layer: 0 });
    }
    // Disjoint sprites commute: batch them while preserving the painter order
    // of every overlapping pair. Copy only their screen rectangle, entirely on
    // GPU. No full-screen per-particle copy and no CPU framebuffer readback.
    visible.sort((a, b) => b.rect.depth - a.rect.depth || a.row.drawOrder - b.row.drawOrder);
    const layers: typeof visible[] = [];
    for (let i = 0; i < visible.length; i++) {
      const item = visible[i]!, a = item.rect;
      for (let j = 0; j < i; j++) {
        const prior = visible[j]!, b = prior.rect;
        if (a.left < b.right && a.right > b.left && a.bottom < b.top && a.top > b.bottom) item.layer = Math.max(item.layer, prior.layer + 1);
      }
      (layers[item.layer] ??= []).push(item);
    }
    for (const layer of layers) {
      let count = 0; this.copyBox.makeEmpty();
      for (const { row, heightScale, rect } of layer) {
        if (this.writeSprite(this.blendSprite.geometry, count, row, this.camera.position, false, heightScale, t)) {
          count++; recordArt(row); if (this.images.get(row.selector)?.animated) drawnTmaps.add(row.selector);
        }
        this.copyBox.min.x = Math.min(this.copyBox.min.x, rect.left); this.copyBox.min.y = Math.min(this.copyBox.min.y, rect.bottom);
        this.copyBox.max.x = Math.max(this.copyBox.max.x, rect.right); this.copyBox.max.y = Math.max(this.copyBox.max.y, rect.top);
      }
      this.blendSprite.geometry.instanceCount = count; this.upload(this.blendSprite.geometry);
      this.renderer.copyTextureToTexture(this.target.texture, this.snapshot, this.copyBox, this.copyBox.min);
      // The copy unbinds the draw framebuffer. Restore the scene and its viewport.
      this.renderer.setRenderTarget(this.target);
      this.renderer.setViewport(vp.x, vp.y, vp.width, vp.height);
      this.renderer.setScissor(vp.x, vp.y, vp.width, vp.height); this.renderer.setScissorTest(true);
      this.renderer.render(this.blendScene, this.camera); this.blendCopies++;
    }
    this.spriteCount = opaqueCount + visible.length;
    if (this.artFrames.size) Object.assign(window, { originalArtMetrics: {
      tick: this.frame.tick.toString(), drawn: drawnArt.length,
      selectors: [...new Set(drawnArt.map(row => row.selector))], sources: [...new Set(drawnArt.map(row => row.source))],
    } });
    this.finalMaterial.uniforms.mapOpen!.value = this.mapOpen;
    this.renderer.setRenderTarget(null); this.renderer.setScissorTest(false); this.renderer.setViewport(0, 0, this.width, this.height); this.renderer.render(this.finalScene, this.screenCamera);
    this.tmapDrawGate.publish(this.frame, this.sourceCamera.yaw, drawnTmaps, this.onTmapDraw);
    this.draws = this.renderer.info.render.calls; this.triangles = this.renderer.info.render.triangles;
    if (force) return true;
    if (this.firstFlight && this.playing) {
      this.firstFlight = false;
      requestAnimationFrame(() => performance.mark('first-flight-paint'));
    }
    this.framesDrawn++;
    if (this.playing && this.lastDraw) { this.frameTimes.push(now - this.lastDraw); if (this.frameTimes.length > 1800) this.frameTimes.shift(); }
    this.lastDraw = this.playing ? now : 0;
    if (now - this.samplesAt > 500) {
      if (this.onDrawRate && this.playing) {
        let duration = 0, count = 0;
        for (let i = this.frameTimes.length - 1; i >= 0 && duration < 500; i--) {
          duration += this.frameTimes[i]!;
          count++;
        }
        if (duration > 0) {
          let simDuration = 0, simCount = 0;
          for (let i = this.simIntervals.length - 1; i >= 0 && simDuration < 1000; i--) {
            simDuration += this.simIntervals[i]!;
            simCount++;
          }
          const simHz = simDuration > 0 ? 1000 * simCount / simDuration : 0;
          this.onDrawRate(1000 * count / duration, simHz);
        }
      }
      const sorted = [...this.frameTimes].sort((a, b) => a - b), percentile = (p: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))] ?? 0;
      Object.assign(window, { originalWorldMetrics: { renderer: 'threejs-local-geometry', gpu: this.gpu,
        frames: this.framesDrawn, samples: sorted.length, fps: sorted.length ? 1000 * sorted.length / sorted.reduce((a, b) => a + b, 0) : 0,
        p50_ms: percentile(.5), p95_ms: percentile(.95), p99_ms: percentile(.99), draw_calls: this.draws, triangles: this.triangles,
        sprites: this.spriteCount, blend_copies: this.blendCopies, terrain_chunks: this.chunks.length, rebuilt_chunks: this.rebuiltChunks,
        width: this.width, height: this.height, tick: this.frame.tick.toString(), terrain_revision: this.frame.terrainRevision.toString(),
        static_palette: this.frame.staticPalette } }); this.samplesAt = now;
    }
    return true;
  }
}
