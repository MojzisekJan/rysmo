/* Manual strict FBX reader check. Build against ufbx revision
 * 1d097696e33b367bb3152b175aeb2d95193f9b6e (MIT OR Unlicense):
 * cc -O2 -std=c99 -I/path/to/ufbx scripts/verify-fbx-ufbx.c /path/to/ufbx/ufbx.c -lm -o /tmp/verify-fbx
 * /tmp/verify-fbx output-directory/model.fbx
 * ufbx is a development check, not bundled in Rysmo.
 */
#include "ufbx.h"
#include <float.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc,char **argv) {
    if (argc!=2) return 2;
    ufbx_load_opts opts={0};
    opts.target_axes=ufbx_axes_right_handed_z_up;
    opts.target_unit_meters=1.0;
    opts.strict=true;
    ufbx_error error;
    ufbx_scene *scene=ufbx_load_file(argv[1],&opts,&error);
    if (!scene) {char message[4096];ufbx_format_error(message,sizeof(message),&error);fprintf(stderr,"%s\n",message);return 1;}
    size_t triangles=0,stored=0,shared=0,non_axis_normals=0;
    double low[3]={DBL_MAX,DBL_MAX,DBL_MAX},high[3]={-DBL_MAX,-DBL_MAX,-DBL_MAX};
    for (size_t i=0;i<scene->meshes.count;i++) {
        ufbx_mesh *mesh=scene->meshes.data[i];
        stored+=mesh->num_triangles;
        if (mesh->instances.count>1) shared++;
        if (!mesh->vertex_normal.exists || !mesh->vertex_uv.exists) return 3;
    }
    for (size_t i=0;i<scene->nodes.count;i++) {
        ufbx_node *node=scene->nodes.data[i];ufbx_mesh *mesh=node->mesh;
        if (!mesh) continue;
        triangles+=mesh->num_triangles;
        for (size_t j=0;j<mesh->num_indices;j++) {
            ufbx_vec3 p=ufbx_transform_position(&node->geometry_to_world,ufbx_get_vertex_vec3(&mesh->vertex_position,j));
            ufbx_vec3 n=ufbx_get_vertex_vec3(&mesh->vertex_normal,j);
            ufbx_vec2 uv=ufbx_get_vertex_vec2(&mesh->vertex_uv,j);
            double xyz[3]={p.x,p.y,p.z};
            for (size_t k=0;k<3;k++) {if (!isfinite(xyz[k])) return 4;low[k]=fmin(low[k],xyz[k]);high[k]=fmax(high[k],xyz[k]);}
            if (!isfinite(n.x+n.y+n.z+uv.x+uv.y)) return 5;
            double length=sqrt(n.x*n.x+n.y*n.y+n.z*n.z);
            if (fabs(length-1.0)>1e-8) return 6;
            if ((fabs(n.x)>0.1)+(fabs(n.y)>0.1)+(fabs(n.z)>0.1)>1) non_axis_normals++;
        }
    }
    printf("{\"reader\":\"ufbx\",\"nodes\":%zu,\"meshes\":%zu,\"shared_meshes\":%zu,\"stored_triangles\":%zu,\"world_triangles\":%zu,\"materials\":%zu,\"textures\":%zu,\"bounds\":[[%.17g,%.17g,%.17g],[%.17g,%.17g,%.17g]],\"non_axis_corner_normals\":%zu,\"strict\":true}\n",scene->nodes.count,scene->meshes.count,shared,stored,triangles,scene->materials.count,scene->textures.count,low[0],low[1],low[2],high[0],high[1],high[2],non_axis_normals);
    ufbx_free_scene(scene);return 0;
}
