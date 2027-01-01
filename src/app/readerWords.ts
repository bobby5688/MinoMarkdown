import type { Language } from './i18n'

/** English text of the reading tools (shelf, notes, bilingual view, reading aloud), loaded with them and not with the app shell. */
const english: Record<string, string> = {
  '书架': 'Shelf', '我的书架': 'My Shelf', '关闭': 'Close', '最近阅读': 'Recent', '收藏': 'Favorite', '待读': 'To Read', '已读': 'Read',
  '仅此文档': 'This document only', '独立外观': 'its own look', '跟随全局': 'same as all', '恢复跟随全局': 'Use the Look of All Documents',
  '字号': 'Size', '行距': 'Line spacing', '风格': 'Style', '紧凑': 'Compact', '舒适': 'Comfortable', '宽松': 'Relaxed',
  '重新选择': 'Choose Again', '取消收藏': 'Remove Favorite', '标为待读': 'Mark as To Read', '标为已读': 'Mark as Read', '清进度': 'Clear Progress', '移出': 'Remove',
  '{n} 分钟': '{n} min',
  '这里还没有文档。打开 Markdown 开始阅读。': 'No documents here yet. Open a Markdown file to start reading.',
  '读取书架失败，原记录已保留': 'The shelf could not be read. Its record was kept.',
  '书架未更新，请刷新后重试': 'The shelf was not updated. Refresh and try again.',
  '文件已变化或无法打开，请重新选择': 'The file changed or cannot be opened. Choose it again.',
  '移出书架并清除单篇外观和计时？保留文件、进度与批注。': 'Remove this from the shelf and clear its own look and reading time? The file, progress and notes are kept.',
  '返回提问处': 'Back to the Question', '从头阅读': 'Read from the Start', '无法保存或恢复阅读位置': 'The reading position could not be saved or restored',
  '批注': 'Notes', '阅读批注': 'Reading notes', '大纲': 'Outline', '关闭批注': 'Close notes', '搜索摘录或批注': 'Search excerpts or notes',
  '颜色筛选': 'Filter by color', '全部': 'All', '黄色': 'Yellow', '绿色': 'Green', '蓝色': 'Blue', '粉色': 'Pink',
  '黄色划线': 'Highlight in yellow', '绿色划线': 'Highlight in green', '蓝色划线': 'Highlight in blue', '粉色划线': 'Highlight in pink',
  '没有匹配的批注': 'No matching notes', '选中正文，添加划线或批注。': 'Select text to highlight it or add a note.',
  '正文': 'Text', '待重新定位': 'To be relocated', '编辑': 'Edit', '重新定位': 'Relocate', '删除': 'Delete', '刷新': 'Refresh', '清空批注': 'Delete All Notes',
  '删除这条划线和批注？': 'Delete this highlight and its note?',
  '删除这篇文档的所有批注和摘录？此操作无法撤销。': 'Delete all notes and excerpts of this document? This cannot be undone.',
  '请先在正文中选中新的范围': 'First select the new range in the text',
  '请选择同一正文段落内的文字，最多 4096 字符': 'Select text within one paragraph, at most 4096 characters',
  '批注读取失败，原记录已保留': 'The notes could not be read. Their record was kept.',
  '批注已变更，已重新读取。请核对后再保存': 'The notes changed elsewhere and were read again. Check them, then save.',
  '批注未保存，请检查存储空间或缩短内容': 'The note was not saved. Check the free space or shorten it.',
  '原文有变化，确认是同一文档并查看旧批注': 'The text changed. Confirm it is the same document and show the old notes',
  '选区操作': 'Selection', '复制': 'Copy', '复制失败': 'Copying failed', '解释': 'Explain', '编辑批注': 'Edit note', '我的批注': 'My note',
  '划线颜色': 'Highlight color', '取消': 'Cancel', '保存批注': 'Save Note',
  '导出笔记': 'Export Notes', '导出阅读笔记': 'Export reading notes', '导出全部，忽略筛选': 'Export all, ignoring the filter', '-阅读笔记.md': '-reading-notes.md',
  '可选 · 生成 AI 摘要': 'Optional · AI summary', '仅发送下列摘录给 {name}，不含批注及对话记录。': 'Only the excerpts below are sent to {name}, without notes or the conversation.',
  '摘录过长，请缩小筛选范围': 'The excerpts are too long. Narrow the filter.', '取消生成': 'Cancel', '确认发送并生成': 'Send and Summarize', '将摘要加入笔记': 'Add the summary to the notes',
  '摘要生成失败，可重试或直接导出': 'The summary failed. Try again, or export without it.', '没有符合筛选条件的批注': 'No notes match the filter', '另存 Markdown · {n} 条': 'Save Markdown · {n}',
  '已导出 {name}': 'Exported {name}', '无法导出，请选择未打开的其他 Markdown 文件': 'The export failed. Choose another Markdown file that is not open.',
  '双语对照': 'Side by Side', '章节双语对照': 'Translation of a section', '关闭双语对照': 'Close the translation', '选择章节': 'Section', '目标语言': 'Target language',
  '仅发送下方待译和已过期的原文到 {name}。排除代码、公式、链接地址和私人批注。': 'Only the untranslated and outdated text below is sent to {name}, without code, formulas, link addresses or private notes.',
  '取消翻译': 'Cancel', '确认翻译 {n} 段': 'Translate ({n})', '本节没有可翻译的正文。': 'This section has no text to translate.', '第 {n} 段': 'Paragraph {n}',
  '待译': 'not translated', '完成': 'done', '已过期': 'outdated', '失败': 'failed', '段落过长，已跳过': 'too long, skipped', '重试此段': 'Try Again', '定位原文': 'Show in document',
  '朗读': 'Read Aloud', '离线朗读': 'Read aloud offline', '正在读取本机语音…': 'Reading the installed voices…', '未找到可用的 Windows 本机桌面语音': 'No installed Windows desktop voice was found',
  '没有可朗读的正文': 'There is no text to read', '本机语音': 'Voice', '语速': 'Speed', '正常语速': 'Normal speed', '睡眠定时': 'Sleep timer', '不定时': 'No timer',
  '从这里开始': 'Start Here', '上句': 'Previous', '下句': 'Next', '暂停': 'Pause', '继续': 'Resume', '停止': 'Stop', '回到朗读处': 'Back to the Sentence', '关闭朗读': 'Close reading aloud',
  '另一窗口正在朗读': 'Another window is reading aloud', '无法朗读，请检查本机语音': 'Reading aloud failed. Check the installed voices.', '语音播放失败': 'The voice stopped with an error',
}

/** Text of the reading tools in the language of the interface, with its `{…}` placeholders filled in. */
export function readerText(language: Language) {
  return (text: string, values: Record<string, string | number> = {}): string =>
    (language === 'en-US' ? english[text] ?? text : text).replace(/\{(\w+)\}/g, (whole, key: string) => String(values[key] ?? whole))
}
