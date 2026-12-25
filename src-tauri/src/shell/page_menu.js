document.addEventListener('contextmenu', event => {
    const { target } = event;
    const selection = getSelection();
    const editing = target instanceof Element && target.closest(':read-write');
    const selected = !selection.isCollapsed && selection.containsNode(target, true);
    if (!editing && !selected) event.preventDefault();
}, true);
