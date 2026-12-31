'use strict';
const $ = selector => document.querySelector(selector);
const holder = $('#holder'), reader = $('#book'), stage = $('main');
const spine = $('#spine');
const offline = $('#offline-guide');
const colors = ['#b4363b','#ad511b','#956704','#337456','#3464a5','#674495','#974264','#3e4853','#62737b'];
const pad = value => String(value).padStart(2,'0');
const el = (tag, text, cls) => {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (cls) node.className = cls;
    return node;
};
let flip, chapters = [], pages = [], current = 0, single = false, forceSingle = false;
let tag, loading = false, noticeTimer;
let readingSize = Number(document.documentElement.dataset.readingSize);
let pendingSave = Promise.resolve();
function applySize() {
    document.documentElement.style.setProperty('--type-step', (readingSize-17)+'px');
    $('#smaller').disabled=readingSize<=14;
    $('#larger').disabled=readingSize>=24;
    $('#smaller').title=readingSize<=14?'Minimum text size reached':'Decrease text size';
    $('#larger').title=readingSize>=24?'Maximum text size reached':'Increase text size';
    $('#resetSize').title='Reset to 17 px · Current size '+readingSize+' px';
}
function resizeText(size) {
    if (flip && flip.getState()!=='read') return;
    readingSize=Math.max(14,Math.min(24,size));
    applySize();
    if (flip) compose(chapters,true);
    notice('Chapter text · '+readingSize+' px');
    if (offline) return;
    // Serialize writes so a burst of clicks always saves the final choice.
    const body=String(readingSize);
    pendingSave=pendingSave.then(async()=>{
        const res=await fetch('font-size',{method:'POST',headers:{'X-Guide-Size':'1'},body,keepalive:true});
        if (!res.ok) throw Error();
    }).catch(()=>notice('Text size changed for this window only. Could not save preference.'));
}
$('#smaller').onclick=()=>resizeText(readingSize-1);
$('#resetSize').onclick=()=>resizeText(17);
$('#larger').onclick=()=>resizeText(readingSize+1);
applySize();
function notice(message) {
    clearTimeout(noticeTimer);
    $('#notice').textContent = message;
    $('#notice').hidden = false;
    noticeTimer = setTimeout(() => $('#notice').hidden = true, 3500);
}
function command(text, action, label) {
    const b = el('button', text);
    if (label) { b.title = label; b.setAttribute('aria-label', label); }
    b.onclick = action;
    return b;
}
function cover(back) {
    const node = el('div', undefined, 'jacket');
    node.append(el('div', '', 'seam'), el('small', 'Monkey Tactics   /   Personal computer series'));
    const heading = el('h1', 'Monkey');
    heading.append(el('br'), 'Commander');
    const badge = el('div', undefined, 'badge');
    const label = el('div', back ? 'End of guide' : 'User’s Guide');
    label.append(el('span','WINDOWS   +   LINUX   +   C64 ULTIMATE','edition'));
    badge.append(label, $('#brand svg').cloneNode(true));
    node.append(heading, el('div','','vista'), badge);
    return node;
}
function leaf(chapter, title) {
    const node = el('div',undefined,'leaf');
    if (chapter!=null) node.classList.add('chapter');
    const header = el('header'), footer = el('footer');
    header.append('Monkey Commander',el('span','','rain'));
    footer.append(el('span',title),el('span',pad(pages.length)));
    const copy = el('div',undefined,'copy');
    node.append(header,copy,footer);
    pages.push({chapter,node,copy});
    return copy;
}
// The optional image title describes a viewport in the original screenshot
// and numbered captions. Keep the original image available for full-size use.
function annotate(image) {
    const [frame,...labels]=image.title.split('|').map(s=>s.trim());
    const [size,x,y,w,h]=frame.split(/\s+/).map(Number);
    const entries=labels.map(line=>line.match(/^(\d+)\s+(\d+)\s+(.+)$/));
    if (![size,x,y,w,h].every(Number.isSafeInteger) || Math.min(x,y)<0 ||
        Math.min(w,h)<1 || x+w>size || !entries.length ||
        entries.some(m=>!m || +m[1]<x || +m[1]>x+w || +m[2]<y || +m[2]>y+h)) return;
    const figure=el('span',undefined,'plate');
    const view=el('span',undefined,'detail');
    const key=el('span',undefined,'legend');
    view.style.setProperty('--ratio',String(w/h));
    image.replaceWith(figure);
    figure.append(view,key);
    image.removeAttribute('title');
    image.style.width=(100*size/w)+'%';
    image.style.left=(-100*x/w)+'%';
    image.style.top=(-100*y/h)+'%';
    view.append(image);
    entries.forEach(([,left,top,label],i)=>{
        const pin=el('span',String(i+1),'pin');
        pin.style.left=((Number(left)-x)*100/w)+'%';
        pin.style.top=((Number(top)-y)*100/h)+'%';
        pin.setAttribute('aria-hidden','true');
        view.append(pin);
        const desc=el('span',label);
        desc.prepend(el('b',String(i+1)));
        key.append(desc);
    });
}
// A link labeled with a heading opens that section. Resolve after pagination
// so forward references and links across changes in type size stay accurate.
function referencePage(chapter, label) {
    return chapter.sections.find(section=>section.title===label)?.page ?? chapter.start;
}
// Measure unscaled sheets again after text size or chapter changes.
function paginate(chapter, index) {
    const body = el('div');
    body.innerHTML = chapter.html;
    const heading = body.querySelector('h1');
    heading?.remove();
    // Only a bold line at the start of a step is a heading. A shortcut
    // in the middle of a sentence must stay on the same line as its verb.
    for (const item of body.querySelectorAll('ol > li')) {
        const first=item.firstChild;
        if (first?.tagName==='STRONG' && first.nextSibling?.textContent.startsWith('\n'))
            first.classList.add('step-title');
    }
    for (const quote of body.querySelectorAll('blockquote')) {
        quote.dataset.label = quote.className.replace('markdown-alert-','').toUpperCase();
    }
    for (const link of body.querySelectorAll('a')) {
        const ref=link.getAttribute('href').match(/^#chapter-(\d{2})$/);
        if (ref) {
            const target=chapters.find(c=>c.file.startsWith(ref[1]+'-'));
            if (!target) { link.replaceWith(link.textContent); continue; }
            link.className='reference';
            link.title='Go to '+target.title;
            link.onclick=e=>{e.preventDefault();jump(referencePage(target,link.textContent));};
            continue;
        }
        link.target='_blank';
        link.rel='noopener noreferrer';
    }
    for (const image of body.querySelectorAll('img')) {
        annotate(image);
        image.tabIndex=0;
        image.setAttribute('role','button');
        image.setAttribute('aria-label','Enlarge '+image.alt);
        image.addEventListener('keydown',e=>{
            if (e.key==='Enter'||e.key===' ') {e.preventDefault();image.click();}
        });
        // Zooming a screenshot should not initiate a page turn.
        for (const event of ['mousedown','touchstart']) image.addEventListener(event,e=>e.stopPropagation());
    }
    chapter.start = pages.length;
    chapter.sections = [];
    const fresh = () => {
        const copy = leaf(index, chapter.title);
        $('#measure').replaceChildren(copy.parentNode);
        return copy;
    };
    let copy = fresh();
    copy.append(el('div','CHAPTER '+pad(index+1),'eyebrow'), el('h1',chapter.title));
    const full = () => copy.offsetHeight > 506;
    function add(block) {
        if (block.tagName === 'HR') {if (copy.children.length) copy = fresh(); return;}
        copy.append(block);
        if (!full()) return;
        block.remove();
        // Fill the available space with whole steps or rows. Keep the
        // numbering across pages and repeat table headings once per page.
        if (block.matches('ol,ul') && block.children.length > 1) {
            let i = Number(block.getAttribute('start') || 1) - 1;
            for (const item of Array.from(block.children)) {
                const list = block.cloneNode(false);
                list.style.counterReset = 'item '+i++;
                list.append(item);
                add(list);
            }
            return;
        }
        if (block.matches('table') && block.rows.length > 2) {
            let part;
            for (const row of Array.from(block.rows).slice(1)) {
                if (part?.parentNode === copy) {
                    part.append(row);
                    if (!full()) continue;
                    row.remove();
                    copy = fresh();
                }
                part = el('table');
                part.append(block.rows[0].cloneNode(true), row);
                add(part);
            }
            return;
        }
        if (copy.children.length) {
            const last = copy.lastElementChild;
            const keep = last.matches('h2,h3,h4') && copy.children.length > 1;
            copy = fresh();
            if (keep) copy.append(last);
            copy.append(block);
            if (!full()) return;
            block.remove();
        }
        // Large text can push an illustrated caption past the bottom of
        // the sheet. Fit the picture before the prose fallback loses it.
        const detail=block.querySelector('.detail');
        if (detail) {
            copy.append(block);
            const height=detail.offsetHeight-(copy.offsetHeight-506)-2;
            detail.style.setProperty('--picture-height', Math.max(140,height)+'px');
            if (!full()) return;
            block.remove();
        }
        // A single very long block can exceed even an empty sheet.
        const text = block.textContent.trim();
        if (text.length < 2) return;
        const middle = Math.floor(text.length/2);
        const space = text.lastIndexOf(' ',middle);
        const cut = space > middle/2 ? space : middle;
        add(el('p',text.slice(0,cut)));
        add(el('p',text.slice(cut).trim()));
    }
    for (const block of Array.from(body.children)) add(block);
    if (!copy.children.length) pages.pop();
    for (let page=chapter.start; page<pages.length; page++) {
        for (const h of pages[page].copy.querySelectorAll('h2,h3')) {
            chapter.sections.push({title:h.textContent,page,sub:h.tagName==='H3'});
        }
    }
    // A full-page illustration often leaves room for a short directory on
    // the facing title page. Use real section destinations after reflow.
    const first=pages[chapter.start].copy;
    if (first && !first.querySelector('h2,h3,img')) {
        $('#measure').replaceChildren(first.parentNode);
        const items=chapter.sections.filter(s=>!s.sub);
        const count=Math.min(items.length,Math.floor((470-first.offsetHeight)/25));
        if (count>=3) {
            const topics=el('div',undefined,'topics');
            topics.append(el('div',count===items.length?'In this chapter':'Selected topics','eyebrow'));
            first.append(topics);
            for (let j=0;j<count;j++) {
                const {title,page}=items[Math.round(j*(items.length-1)/(count-1))];
                const link=command(title,()=>jump(page));
                link.dataset.page=page;
                link.append(el('span',pad(page)));
                topics.append(link);
                if (first.offsetHeight>506) { link.remove();break; }
            }
            if (topics.children.length<4) topics.remove();
        }
    }
    // Start every chapter on the left of a fresh spread.
    if (pages.length % 2 === 0) {
        const end = leaf(index,chapter.title);
        end.append(el('div','CHAPTER '+pad(index+1),'eyebrow'), el('h2','Notes'));
        for (let i=0;i<12;i++) end.append(el('hr'));
    }
    $('#measure').replaceChildren();
}
function compose(docs,resizing=false) {
    const previous = chapters[pages[current]?.chapter];
    const offset = previous ? current-previous.start : 0;
    const atBack = current>0 && current===pages.length-1;
    // Anchor the first visible words instead of the old page number. A
    // paragraph can move several sheets when a long chapter reflows.
    const words = node=>node?.textContent.replace(/\s/g,'').length || 0;
    const length = page=>words(page.copy)-words(page.copy.querySelector('.topics'));
    let anchor=0;
    if (resizing && previous) {
        for (let i=previous.start;i<current;i++) anchor+=length(pages[i]);
    }
    chapters = docs.map(doc => {
        const div=el('div');
        div.innerHTML=doc.html;
        return {...doc,title:div.querySelector('h1')?.textContent || doc.file};
    });
    pages=[{node:cover(false)}];
    const contents=leaf(null,'User’s Guide');
    contents.append(el('div','USER’S GUIDE','eyebrow'),el('h1','Contents'));
    const intro=leaf(null,'Getting around');
    intro.append(el('div','MONKEY COMMANDER','eyebrow'),el('h1','Welcome'),
        el('p','Start at 01 to connect. Try a project in 14 or look up a term in 15. Expand a chapter in Contents or press Ctrl+F to search.'),
        $('#computer').content.cloneNode(true),
        el('p','Turn pages with the arrow keys. Click a picture to enlarge it. Use A− and A+ to resize text. Print also lets you save a PDF.'));
    chapters.forEach(paginate);
    contents.classList.toggle('compact',chapters.length>10);
    pages.push({node:cover(true)});
    const tabs=$('#tabs');
    tabs.replaceChildren();
    chapters.forEach((chapter,i) => {
        const go = () => jump(chapter.start);
        const button=command(pad(i+1),go,chapter.title);
        button.style.setProperty('--tab',colors[i%colors.length]);
        tabs.append(button);
        if (i < 14 || chapters.length === 15) {
            const line=command(pad(i+1)+'   '+chapter.title,go);
            line.className='toc';
            line.append(el('span',pad(chapter.start)));
            contents.append(line);
        } else if (i===14) contents.append(command('All chapters…',()=>drawer(true)));
    });
    const sheets=pages.map(({node},i)=>{
        const sheet=el('div',undefined,'sheet');
        if (!i || i===pages.length-1) { sheet.dataset.density='hard'; sheet.classList.add('hard'); }
        sheet.append(node);
        return sheet;
    });
    if (!flip) {
        layout();
        flip=new St.PageFlip(reader,{
            width:480,height:620,minWidth:300,minHeight:150,maxWidth:1000,maxHeight:1300,
            size:'stretch',usePortrait:true,autoSize:false,showCover:true,
            startZIndex:0, flippingTime:matchMedia('(prefers-reduced-motion: reduce)').matches?50:670,
            maxShadowOpacity:.34,drawShadow:true,clickEventForward:true,showPageCorners:true
        });
        flip.on('flip',event=>sync(event.data));
        flip.loadFromHTML(sheets);
        sync(0);
    } else {
        const dest=chapters.find(c=>c.file===previous?.file);
        let start=atBack?pages.length-1:Math.min(current,pages.length-1);
        if (dest) {
            const last=(chapters[chapters.indexOf(dest)+1]?.start || pages.length-1)-1;
            start=resizing?dest.start:Math.min(dest.start+offset,last);
            while (resizing && start<last && anchor>=length(pages[start])) {
                anchor-=length(pages[start++]);
            }
        }
        flip.turnToPage(0);
        flip.updateFromHtml(sheets);
        flip.turnToPage(start);
        sync(flip.getCurrentPageIndex());
        if (!resizing) notice('Guide refreshed');
    }
    // Keep the rings inside the page stacking context. StPageFlip 2.0.7 draws
    // resting sheets at 1, the revealed sheet at 3 and the turning sheet at 5.
    // updateFromHtml replaces the entire block contents on each Markdown edit.
    flip.getUI().getDistElement().prepend(spine);
    const printed=pages.map(({node},i)=>{
        const copy=node.cloneNode(true);
        copy.id='page-'+i;
        for (const b of copy.querySelectorAll('.topics button')) {
            const ref=el('a');
            ref.href='#page-'+b.dataset.page;
            ref.append(...b.childNodes);
            b.replaceWith(ref);
        }
        for (const ref of copy.querySelectorAll('a.reference')) {
            const chapter=chapters.find(c=>c.file.startsWith(ref.hash.slice(-2)+'-'));
            ref.href='#page-'+referencePage(chapter,ref.textContent);
        }
        return copy;
    });
    const welcome=printed[2].querySelectorAll('p');
    welcome[0].textContent='Connect your first C64 in chapter 01. Choose a project in 14 or look up a term in 15. The contents and glossary link to chapters.';
    welcome[1].textContent='Numbers beside a screenshot match the notes below it. Follow an arrow from a menu to its next command.';
    printed[1].querySelectorAll('.toc').forEach((b,i)=>{
        const link=el('a',undefined,'toc');
        link.href='#page-'+chapters[i].start;
        link.append(...b.childNodes);
        b.replaceWith(link);
    });
    $('#printBook').replaceChildren(...printed);
    list();
}
function layout() {
    const w=stage.clientWidth-98, h=stage.clientHeight-58;
    single=forceSingle || w<606 || h<393;
    const width=Math.max(1,Math.floor(Math.min(single?Math.min(w+28,590):w/2,h*480/620)));
    holder.classList.toggle('single',single);
    holder.style.width=width*(single?1:2)+'px';
    holder.style.height=width*620/480+'px';
    holder.style.setProperty('--scale',width/480);
    $('#zoom').textContent=forceSingle?'Two pages':'One page';
    $('#zoom').hidden=w<606 || h<393;
    if (flip) {flip.update();sync(flip.getCurrentPageIndex());}
}
function sync(i) {
    current=i;
    const front=i===0,back=i===pages.length-1;
    const chapter=pages[i]?.chapter;
    holder.classList.toggle('front',front);
    holder.classList.toggle('back',back);
    $('#previous').disabled=front;
    $('#next').disabled=back;
    $('#edit').disabled=!!offline || !chapters[chapter];
    $('#edit').title=chapters[chapter]?'Edit this chapter':'Open a chapter to edit its text';
    $('#previous').title=front?'You are on the front cover':'Previous page (←)';
    $('#next').title=back?'You are on the back cover':'Next page (→)';
    $('#location').textContent=front?'Front cover':back?'Back cover':
        (chapters[chapter]?.title || 'Introduction')+'   ·   '+i+(single?'':'–'+(i+1))+' / '+(pages.length-2);
    Array.from($('#tabs').children).forEach((b,k)=>b.setAttribute('aria-current',String(k===chapter)));
}
function jump(i) {
    drawer(false);
    flip.turnToPage(i);
    sync(flip.getCurrentPageIndex());
}
function list() {
    const query=$('input').value.trim().toLowerCase();
    const nav=$('#list');
    nav.replaceChildren();
    $('#listTitle').textContent=query?'Search results':'Contents';
    if (!query) {
        chapters.forEach((c,i)=>{
            const row=el('div',undefined,'chapterRow');
            const b=command(pad(i+1)+'   '+c.title,()=>jump(c.start));
            b.append(el('small','p. '+c.start));
            b.classList.toggle('active',pages[current]?.chapter===i);
            row.append(b);
            nav.append(row);
            if (!c.sections.length) return;
            const sections=el('div',undefined,'sections');
            sections.hidden=true;
            sections.id='sections-'+i;
            const toggle=command('›',()=>{
                sections.hidden=!sections.hidden;
                toggle.setAttribute('aria-expanded',String(!sections.hidden));
                if (!sections.hidden) row.scrollIntoView({block:'nearest'});
            },'Sections in '+c.title);
            toggle.setAttribute('aria-expanded','false');
            toggle.setAttribute('aria-controls',sections.id);
            row.append(toggle);
            for (const {title,page,sub} of c.sections) {
                const link=command(title,()=>jump(page));
                link.classList.toggle('sub',sub);
                link.append(el('small','p. '+page));
                sections.append(link);
            }
            nav.append(sections);
        });
    } else {
        pages.forEach(({copy,chapter},i)=>{
            if (chapter==null) return;
            // Keep adjacent cells separate in shortcut and port lookups.
            const text=Array.from(copy.children,n=>n.matches('.topics')?'':n.matches('table')
                ? Array.from(n.querySelectorAll('th,td'),cell=>cell.textContent).join(' ')
                : n.textContent).join(' ').replace(/\s+/g,' ');
            const pos=text.toLowerCase().indexOf(query);
            if(pos<0)return;
            const b=command('',()=>jump(i));
            const snippet=el('div');
            snippet.append(el('strong',chapters[chapter].title+' · '+i),el('br'),el('small',text.slice(Math.max(0,pos-28),pos+query.length+45)));
            b.append(snippet);
            nav.append(b);
        });
        if (!nav.children.length) nav.append(el('p','No matching pages'));
    }
}
function drawer(open) {
    $('#drawer').hidden=!open;
    $('#contents').setAttribute('aria-expanded',String(open));
    if (open) list();
    else { $('input').value=''; $('input').blur(); }
}
$('#contents').onclick=()=>drawer($('#drawer').hidden);
$('#hide').onclick=()=>drawer(false);
$('input').oninput=()=>drawer(true);
$('input').onfocus=()=>drawer(true);
$('#cover').onclick=()=>jump(0);
$('#next').onclick=()=>flip?.flipNext('bottom');
$('#previous').onclick=()=>flip?.flipPrev('bottom');
$('#zoom').onclick=()=>{forceSingle=!forceSingle;layout();};
$('#print').onclick=()=>window.print();
$('#edit').onclick=async()=>{
    const doc=chapters[pages[current]?.chapter];
    if (!doc) return;
    try {
        const res=await fetch('edit/'+encodeURIComponent(doc.file),{method:'POST',headers:{'X-Guide-Edit':'1'}});
        if (!res.ok) throw Error();
        notice('Editing '+doc.file+' · Save to refresh');
    } catch {notice('Cannot open the editor. Reopen the guide from Monkey Commander.');}
};
reader.addEventListener('click',event=>{
    if (event.target.matches('img')) {
        const original=event.target.closest('.plate') || event.target;
        const enlarged=original.cloneNode(true);
        const img=enlarged.querySelector('img') || enlarged;
        for (const attr of ['tabindex','role','aria-label']) img.removeAttribute(attr);
        $('#photo').lastElementChild.replaceWith(enlarged);
        $('#photo').showModal();
    }
});
$('#photo button').onclick=()=>$('#photo').close();
document.addEventListener('keydown',e=>{
    if ($('#photo').open) return;
    if (e.ctrlKey && e.key.toLowerCase()==='f') {e.preventDefault();$('input').focus();return;}
    if (e.key==='Escape') drawer(false);
    if (e.target.matches('input')) {
        if (e.key==='Enter') $('#list button')?.click();
        return;
    }
    if (!flip) return;
    if (['ArrowRight','PageDown'].includes(e.key)) $('#next').click();
    if (['ArrowLeft','PageUp'].includes(e.key)) $('#previous').click();
    if (e.key==='Home') jump(0);
    if (e.key==='End') jump(pages.length-1);
});
new ResizeObserver(layout).observe(stage);
async function refresh() {
    if (loading || document.hidden || (flip && flip.getState()!=='read')) return;
    loading=true;
    try {
        const res=await fetch('chapters',{cache:'no-store',headers:tag?{'If-None-Match':tag}:{}});
        if(res.status===304)return;
        if(!res.ok)throw Error('Could not load chapters. Save files as UTF-8.');
        const docs=await res.json();
        if(!docs.length)throw Error('No Markdown chapters found.');
        compose(docs);
        tag=res.headers.get('etag');
    } catch(e) {
        if (!flip) $('#location').textContent='Guide unavailable';
        notice(e instanceof TypeError?'Reopen the guide from Monkey Commander.':e.message);
        console.error(e);
    } finally {loading=false;}
}
if (offline) {
    const {docs,pictures}=JSON.parse(offline.textContent);
    for (const doc of docs) {
        doc.html=doc.html.replace(/src="(images\/[^"]+)"/g,(_,name)=>'src="'+pictures[name]+'"');
    }
    compose(docs);
} else {
    refresh();
    setInterval(refresh,2000);
    document.addEventListener('visibilitychange',refresh);
}
