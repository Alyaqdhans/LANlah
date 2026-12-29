/** Says which list this site was made of, see `scripts/changed.mjs`. */
import { mark } from '../../plugins/list';

export const GET = () => new Response(`${mark}\n`);
