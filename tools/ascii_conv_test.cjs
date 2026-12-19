// Test du moteur de l applet ASCII art :  node tools/ascii_conv_test.cjs assets/popups/ascii_conv.js
const A = require(require("path").resolve(process.argv[2]));
const assert = require("assert");
const px = (w, h, f) => { const d = new Uint8ClampedArray(w*h*4); for (let y=0;y<h;y++) for (let x=0;x<w;x++){ const [r,g,b]=f(x,y); const i=(y*w+x)*4; d[i]=r;d[i+1]=g;d[i+2]=b;d[i+3]=255;} return {width:w,height:h,data:d}; };
const base = { jeu:"standard", fond:"sombre", inverse:false, couleur:false, contraste:0, luminosite:0 };
// 1. grille : image carrée, cellule 0.5 => lignes = moitié des colonnes
let g = A.grille(100,100,80,0.5); assert.deepStrictEqual(g,{colonnes:80,lignes:40});
assert.deepStrictEqual(A.grille(200,100,80,0.5),{colonnes:80,lignes:20});
assert.deepStrictEqual(A.grille(10,10000,80,0.6).lignes, 400); // plafond
assert.strictEqual(A.grille(100,100,99999,0.5).colonnes, 500);
// 2. noir -> sparse, blanc -> dense sur fond sombre
let r = A.convertir(px(2,1,(x)=>x?[255,255,255]:[0,0,0]), base);
assert.strictEqual(r.lignesTexte[0], " @");
// 3. fond clair : inverse
r = A.convertir(px(2,1,(x)=>x?[255,255,255]:[0,0,0]), {...base, fond:"clair"});
assert.strictEqual(r.lignesTexte[0], "@ ");
// 4. fond clair + inverse = de nouveau clair=dense
r = A.convertir(px(2,1,(x)=>x?[255,255,255]:[0,0,0]), {...base, fond:"clair", inverse:true});
assert.strictEqual(r.lignesTexte[0], " @");
// 5. tous les jeux : extremes sparse/dense, longueur >= 2, aucun jeu inconnu ne plante
for (const j of Object.keys(A.JEUX)) { const rr = A.convertir(px(2,1,(x)=>x?[255,255,255]:[0,0,0]), {...base,jeu:j}); const ch=Array.from(rr.lignesTexte[0]); assert.strictEqual(ch[0], " "); assert.notStrictEqual(ch[1], " "); }
assert.strictEqual(A.convertir(px(1,1,()=>[255,255,255]), {...base,jeu:"nimporte"}).lignesTexte[0], "@");
// 6. contraste/luminosite bornes
assert.strictEqual(A.ajuster(100,0,0),100); assert.strictEqual(A.ajuster(100,0,100),255); assert.strictEqual(A.ajuster(100,0,-100),0);
assert.strictEqual(A.ajuster(100,9999,0)<=255,true);
// 7. couleur : une couleur par cellule, plages regroupees
r = A.convertir(px(4,1,(x)=>x<2?[255,0,0]:[0,0,255]), {...base,couleur:true});
assert.strictEqual(r.couleurs.length, 12);
const p = A.plages(r,0); assert.strictEqual(p.length, 2); assert.strictEqual(p[0].r, 248); assert.strictEqual(p[1].b, 248);
assert.strictEqual(p[0].texte.length + p[1].texte.length, 4);
// noir et blanc : une plage sans couleur
assert.strictEqual(A.plages(A.convertir(px(3,1,()=>[9,9,9]),base),0)[0].r, undefined);
// 8. pixel noir en couleur + luminosite : gris
r = A.convertir(px(1,1,()=>[0,0,0]), {...base,couleur:true,luminosite:50}); assert.ok(r.couleurs[0] > 100);
// 9. export texte + html (echappement, couleurs)
r = A.convertir(px(2,2,()=>[255,255,255]), base); assert.strictEqual(A.versTexte(r), "@@\n@@\n");
const h = A.versHtml(A.convertir(px(2,1,()=>[255,0,0]),{...base,couleur:true,jeu:"detail"}), {...base, taille:10});
assert.ok(h.includes("color:#f80000") && h.includes("font:10px/1 monospace") && h.includes("<pre>"));
assert.ok(!A.versHtml(r,{...base,taille:8}).includes("<span"));
assert.ok(A.versHtml({colonnes:1,lignes:1,lignesTexte:["<&>"],couleurs:null},base).includes("&lt;&amp;&gt;"));
// 10. caracteres hors plan de base (braille ok, emoji = 2 unites) : Array.from garde un caractere par cellule
const pts = A.convertir(px(3,1,(x)=>[x*127,x*127,x*127]), {...base,jeu:"points"}); assert.strictEqual(Array.from(pts.lignesTexte[0]).length, 3);
console.log("ascii_conv : 10 groupes de verifications OK");
