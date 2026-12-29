/** Words that every page has. Whatever is missing in one language does not compile. */

export type Language = 'en' | 'ar';

export const languages = {
    en: { name: 'English', dir: 'ltr' },
    ar: { name: 'العربية', dir: 'rtl' },
} as const;

const en = {
    skip: 'Skip to content',
    menu: 'Menu',
    theme: 'Switch between light and dark',
    guide: 'Guide',
    inside: 'How it works',
    plugins: 'Plugins',
    source: 'Source code',
    home: 'Home',
    elsewhere: 'Links',
    next: 'Next step',
    search: 'Search the guide',
    nothing: 'No results.',
    results: 'Results:',
    copy: 'Copy',
    copied: 'Copied',
    stop: 'Stop the animation',
    film: 'What happens on the line',
};

const ar: typeof en = {
    skip: 'انتقل إلى المحتوى',
    menu: 'القائمة',
    theme: 'تبديل الوضع الفاتح والداكن',
    guide: 'الدليل',
    inside: 'كيف يعمل',
    plugins: 'الإضافات',
    source: 'الشيفرة المصدرية',
    home: 'الرئيسية',
    elsewhere: 'روابط',
    next: 'الخطوة التالية',
    search: 'ابحث في الدليل',
    nothing: 'لا توجد نتائج.',
    results: 'عدد النتائج:',
    copy: 'نسخ',
    copied: 'نُسخ',
    stop: 'أوقف الحركة',
    film: 'ما يحدث على الخط',
};

export const words = { en, ar };

export const GITHUB = 'https://github.com/Alyaqdhans/LANlah';

/** An address on this site, for a language. */
export function address(language: Language, path = ''): string {
    const base = import.meta.env.BASE_URL.replace(/\/$/, '');
    return `${base}/${language === 'en' ? '' : `${language}/`}${path}`;
}

/** Tells the styles how long a name in a list is, so that it only grows as far as it fits. */
export const length = (name: string) => `--letters: ${[...name].length}`;
