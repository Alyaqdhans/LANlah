/** The pictures of plugins, so that nobody has to load them from elsewhere. */
import type { APIRoute } from 'astro';
import { load, nameOf, plugins } from '../../../plugins/list';

export const getStaticPaths = () =>
    plugins.flatMap(({ id, pictures = [] }) =>
        pictures.map((picture) => ({
            params: { id, picture: nameOf(picture) },
            props: { file: picture.file },
        })),
    );

export const GET: APIRoute<{ file: string }> = async ({ props }) =>
    new Response(new Uint8Array(await load(props.file)), { headers: { 'Content-Type': 'image/webp' } });
