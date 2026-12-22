// The "slug" format.
export const name = 'slug';
export const apply = (text) => text.toLowerCase().split(/\s+/).filter(Boolean).join('-');
