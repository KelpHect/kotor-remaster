// Lane nature (docs/remaster/nature.md): the frame block's nature fields, after frameParams in set 4 binding 0
// (VulkanScene::setRemasterPass writes them while a scene light file may ask for "nature"):
//   natureWind       xy: direction (unit), z: strength, w: scene time (s)
//   natureTime       x: the last frame's scene time, y: gustiness, z: gust speed (m/s), w: 1 when the block is on
//   natureAmp        trunk (per metre of height), branch (m), leaf (m), grass (share of the blade's height)
//   natureGrass      x: full grass density out to (m), y: the field's end (m), z: ground blend (share of the
//                    height), w: root occlusion
//   natureLight      x: translucency, y: sheen, z: the share of grass blades that flower, w: the flowers' hue (0..1)
//   natureSun        xyz: toward the key light (kotor::sunDirection), w: 1 when it lights
//   natureSunColour  rgb: its colour, display-referred (Scene::diffuse)
#define NATURE_FRAME_FIELDS \
    vec4 natureWind;        \
    vec4 natureTime;        \
    vec4 natureAmp;         \
    vec4 natureGrass;       \
    vec4 natureLight;       \
    vec4 natureSun;         \
    vec4 natureSunColour;
