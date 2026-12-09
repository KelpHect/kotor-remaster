// A thin card: a cutout texture (a leaf, a grass blade, a fence, a grate) drawn alpha tested or blended. Its smallest
// mip holds the texture's mean alpha; a cutout's is well below 1 (danm14aa lda_leaf02 0.35, kas_m23aa lka_leaf03 and
// lka_tree05 0.4), a wall's or a character's 1. An environment-mapped batch's alpha is the map's mask, not cover.
// Needs `sceneTexture` (set 0 binding 0) from the including shader.
const float kThinCardMeanAlpha = 0.9;
bool thinCard(vec2 uv, bool alphaTestedOrBlended, bool environmentMapped)
{
    return alphaTestedOrBlended && !environmentMapped && textureLod(sceneTexture, uv, 16.0).a < kThinCardMeanAlpha;
}
