// The game's own sky, sun and stars: not drawn (deferred.glsl paints them).
#ifdef VSH
void main() { gl_Position = ftransform(); }
#else
layout(location = 0) out vec4 color;
void main() { discard; }
#endif
