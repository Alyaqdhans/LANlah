/** Words that every page has. Whatever is missing in one language does not compile. */

export type Language = 'en' | 'ar';

export const languages = {
    en: { name: 'English', dir: 'ltr' },
    ar: { name: 'العربية', dir: 'rtl' },
} as const;

const en = {
    skip: 'Skip to the content',
    menu: 'Menu',
    close: 'Close the menu',
    theme: 'Switch between light and dark',
    guide: 'Guide',
    inside: 'How it works',
    source: 'Source code',
    home: 'What LANlah is',
    elsewhere: 'Elsewhere',
    next: 'The next step',
    search: 'Search the guide',
    nothing: 'Nothing was found.',
};

const ar: typeof en = {
    skip: 'انتقل إلى المحتوى',
    menu: 'القائمة',
    close: 'إغلاق القائمة',
    theme: 'التبديل بين الفاتح والداكن',
    guide: 'الدليل',
    inside: 'كيف يعمل',
    source: 'الشيفرة المصدرية',
    home: 'ما هو LANlah',
    elsewhere: 'أماكن أخرى',
    next: 'الخطوة التالية',
    search: 'ابحث في الدليل',
    nothing: 'لم يُعثر على شيء.',
};

export const words = { en, ar };

export const GITHUB = 'https://github.com/Alyaqdhans/LANlah';

/** An address on this site, for a language. */
export function address(language: Language, path = ''): string {
    const base = import.meta.env.BASE_URL.replace(/\/$/, '');
    return `${base}/${language === 'en' ? '' : `${language}/`}${path}`;
}
