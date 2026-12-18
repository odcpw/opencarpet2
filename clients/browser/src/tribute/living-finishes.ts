// Texture numbers identify PAINT, never gameplay. All views of a family
// share a finish, including the frames the engine publishes in place.
export const finish = {
  cloth: 1, rider: 2, pennant: 3, feather: 4, hide: 5, shell: 6, fur: 7,
  scale: 8, stone: 9, metal: 10, wood: 11, bone: 12, pottery: 13, parchment: 14,
  pearl: 15, energy: 16, fire: 17, water: 18, dust: 19, foliage: 20, web: 21,
  spore: 22, portal: 23, spectral: 24, silk: 25,
} as const;
type Finish = keyof typeof finish;
type Range = readonly [number, number, Finish];

// Endpoints inclusive. A blank frame stays blank even within a sequence.
const ranges: readonly Range[] = [
  [0,7,'rider'], [8,13,'cloth'], [14,21,'shell'], [22,29,'hide'], [30,37,'scale'],
  [38,55,'fire'], [56,56,'stone'], [57,57,'dust'], [58,58,'pearl'], [59,59,'metal'],
  [60,62,'stone'], [63,64,'dust'], [65,65,'energy'], [66,66,'scale'], [67,74,'pearl'],
  [75,76,'foliage'], [77,77,'fire'], [78,79,'stone'], [80,80,'metal'], [81,81,'bone'],
  [82,82,'fire'], [83,84,'foliage'], [85,86,'stone'], [87,87,'foliage'], [88,95,'silk'],
  [96,103,'pennant'], [104,104,'energy'], [105,109,'feather'], [110,115,'cloth'],
  [116,120,'feather'], [121,123,'cloth'], [124,131,'scale'], [132,143,'cloth'],
  [144,144,'energy'], [145,146,'stone'], [147,151,'energy'], [152,154,'fur'],
  [155,157,'cloth'], [158,167,'energy'], [168,168,'portal'], [169,177,'bone'],
  [178,179,'wood'], [180,185,'cloth'], [186,196,'water'], [197,197,'bone'],
  [198,198,'stone'], [199,201,'cloth'], [202,202,'energy'], [203,258,'rider'],
  [259,259,'parchment'], [260,260,'bone'], [261,261,'fire'], [262,262,'metal'],
  [263,270,'fur'], [271,278,'stone'], [279,302,'shell'], [303,310,'hide'],
  [311,327,'water'], [328,391,'hide'], [392,393,'shell'], [394,409,'scale'],
  [410,410,'stone'], [411,418,'bone'], [419,419,'web'], [420,420,'wood'],
  [421,421,'energy'], [422,422,'wood'], [423,423,'pottery'], [424,425,'spore'],
  [426,436,'water'], [437,452,'spectral'], [453,460,'scale'], [461,461,'stone'],
  [462,462,'portal'], [463,463,'fire'], [464,503,'spectral'],
];

const finishes: Finish[] = [];
for (const [first,last,kind] of ranges) {
  for (let i=first;i<=last;i++) finishes[i]=kind;
}

export function surfaceFor(selector: number, bank: number): Finish | undefined {
  // Night and Cave carry luminous markers where Day paints flags.
  if (bank!==0 && selector>=96 && selector<=103) return 'energy';
  if (bank===1 && selector===262) return 'energy';
  if (bank===2 && selector===262) return 'scale';
  return finishes[selector];
}

// One uniform per existing batch. No material-specific program variants.
// Patterns are anchored to the selected pose in texel space. Fade them
// below their sampling limit rather than shimmering on a distant actor.
export const finishGlsl = `
  uniform int surface;
  float stitch(float x, float radius) {
    return 1.-smoothstep(radius*.4,radius,abs(x));
  }
  float fleck(vec2 p) {
    vec3 q=fract(vec3(p.xyx)*vec3(.1031,.1030,.0973));
    q+=dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z)-.5;
  }
  vec3 goldThread(vec3 pigment,float value) {
    return mix(vec3(.25,.109,.043),vec3(.99,.77,.381),value)*(.64+.56*pigment);
  }
  vec3 finishCard(vec3 lit,vec3 dye,vec3 normal,vec3 view,vec2 uv,float rim,
                  float detail,float footprint,float shade) {
    vec2 p=uv/spriteTexel;
    float tone=dot(dye,vec3(.22,.68,.10));
    float edge=1.-max(0.,dot(normal,view));
    float key=max(0.,dot(normal,normalize(view+sunDir)));
    float light=.43+.57*key;
    vec3 glint=mix(vec3(.39,.53,.77),sunColor,.68)*key*key;
    float lens=pow(key,46.);
    vec3 bright=glint*lens;
    // Recover the low values in the blue and red banks without bleaching
    // silhouettes. Thin cutouts only receive the broad response.
    vec3 c=lit+(dye+.025)*(.20-.25*tone)*detail;
    c+=vec3(.076,.088,.105)*edge*rim;
    float cool=moon+emberRim;
    c+=(vec3(.06,.105,.144)+.33*lit)*cool*detail*(1.-smoothstep(.01,.35,tone))*light;
    if(surface==${finish.pearl} || surface==${finish.energy}) {
      vec2 ball=(uv-.5)*2.;
      float r=length(ball);
      float arc=ball.y-.11*sin(ball.x*3.+smokeTime*1.7)+.28*ball.x*ball.x;
      float caustic=stitch(arc-.45,.09)+.39*stitch(arc-.26,.04);
      vec2 spot=ball-vec2(-.32,-.44);
      float reflection=exp(-dot(spot,spot)*34.);
      float border=stitch(r-.85,.12);
      float surge=.82+.13*sin(smokeTime*3.+r*6.);
      vec3 glass=dye*(.08+.16*surge+.14*border)+vec3(.23,.39,.57)*border*.23;
      c = c*.78+glass+detail*(vec3(.49,.65,.89)*reflection+dye*caustic*.37+bright*.22);
      c /= 1.+.61*max(vec3(0.),c-.71);
      return c;
    }
    if(surface==${finish.portal} || surface==${finish.spectral} || surface==${finish.fire}) {
      float curl=sin(uv.x*13.+uv.y*9.-smokeTime*3.)*.5+.5;
      c+=dye*(.16+.32*curl)+vec3(.52,.68,.97)*rim*detail*.16;
      if(surface==${finish.fire}) c+=vec3(1.,.37,.05)*tone*curl*.32;
      if(surface==${finish.portal}) c+=vec3(.15,.39,.46)*stitch(length((uv-.5)*2.)-.74,.09)*detail;
      return c;
    }
    if(surface==${finish.water} || surface==${finish.web}) {
      float ripple=sin(uv.x*11.+uv.y*26.+smokeTime*4.);
      c+=glint*(lens+.28*rim+.12*ripple)*detail;
      return c;
    }
    if(surface==${finish.silk} || surface==${finish.feather}) {
      return c+bright*.21+dye*.04;
    }
    if(detail<.01) return c;
    float fine=1.-smoothstep(.21,.75,footprint);
    float grain=fleck(floor(p*2.))*fine;
    float relief=clamp(.52+shade*.95,.0,1.);
    float accent=detail*(.17+.83*light);
    c*=1.+(.075*grain+.18*(relief-.5))*detail;
    if(surface==${finish.cloth} || surface==${finish.rider} || surface==${finish.pennant}) {
      // Silk warp, narrow edging and a woven diamond border. Keep the
      // native crests and each wizard's actual garments legible.
      float warp=sin(p.x*3.7+p.y*.49)*sin(p.y*4.62)*fine;
      float fold=sin(p.x*.98+1.53*tone+.16*p.y);
      float wave=sin(uv.x*9.+uv.y*.82+smokeTime*3.5);
      float hem=0.;
      vec2 thread=p;
      if(surface==${finish.pennant}) {
        hem=stitch(uv.y-.86,.025)+stitch(uv.y-.38,.02);
        fold=wave; thread.y+=wave*.58;
      } else if(surface==${finish.rider}) {
        // The foreshortened rug sits beneath the feet in all eight views.
        float carpet=smoothstep(.69,.83,uv.y);
        thread.y*=2.7;
        hem=carpet*(.62+.38*rim);
        fold*=1.-carpet;
      } else {
        hem=stitch(uv.y-.855-.012*fold,.015)+stitch(uv.y-.45,.014);
        hem*=smoothstep(.08,.23,tone)*(1.-smoothstep(.55,.8,tone));
      }
      vec2 repeatCell=abs(fract(thread/vec2(7.,6.))-.5);
      float brocade=stitch(repeatCell.x+repeatCell.y-.38,.083);
      c*=1.+detail*(.078*fold+.04*warp+.053*brocade*fine-.05);
      float threadWeight=surface==${finish.rider} ? 1.-smoothstep(.94,2.,footprint) : .25+.75*fine;
      c=mix(c,goldThread(dye,light),min(1.,hem)*accent*(.25+.72*brocade)*threadWeight);
      c+=bright*.16*detail;
    } else if(surface==${finish.fur} || surface==${finish.foliage}) {
      float lock=sin(p.y*.51+tone*3.);
      float tuft=fleck(floor(vec2(p.x*2.2+lock,p.y*.67)));
      c*=1.+.32*tuft*fine;
      c+=vec3(.93,.76,.47)*accent*(.13*rim+.11*lens);
    } else if(surface==${finish.scale} || surface==${finish.shell} || surface==${finish.hide}) {
      vec2 cell=p/vec2(3.8,3.1);
      cell.x+=.5*mod(floor(cell.y),2.);
      vec2 q=fract(cell)-.5;
      float ridge=stitch(q.y+.79*q.x*q.x-.22,.17);
      float plates=surface==${finish.scale}?1.:.38;
      float coat=surface==${finish.hide}?.24:.73;
      c*=1.+plates*fine*(.16-.47*ridge);
      c+=glint*accent*(.11*rim+lens*coat+.19*plates*ridge*fine);
      c+=vec3(.026,.083,.10)*edge*detail;
    } else if(surface==${finish.stone} || surface==${finish.dust} || surface==${finish.spore}) {
      float pits=fleck(floor(p*.79));
      float facets=stitch(sin(p.x*.42+p.y*.32+tone*3.)+pits*.32,.23);
      c*=1.+(.16*pits+.075*grain-.10*facets)*fine;
      c+=accent*(rim*.06+max(0.,tone-.26)*.17)*vec3(.90,.74,.55);
    } else if(surface==${finish.metal} || surface==${finish.bone} || surface==${finish.pottery}) {
      float glaze=surface==${finish.metal}?1.:surface==${finish.bone}?.22:.55;
      c+=bright*glaze*.82*detail+glint*rim*.12;
      if(surface==${finish.pottery}) {
        float line=stitch(uv.y-.27,.025)+stitch(uv.y-.34,.014)+stitch(uv.y-.76,.023);
        c=mix(c,goldThread(dye,light),min(1.,line)*.72*detail);
      }
    } else if(surface==${finish.wood} || surface==${finish.parchment}) {
      float fiber=sin(p.x*2.96+.83*sin(p.y*.37)+tone*4.);
      c*=1.+fine*(.115*fiber+.085*grain);
      c+=vec3(.16,.091,.02)*accent*tone;
    }
    return c;
  }
`;
