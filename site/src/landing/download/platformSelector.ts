export function setUpPlatformSelectors(root: ParentNode) {
  for (const chooser of root.querySelectorAll<HTMLElement>('[data-platform-selector]')) {
    const group = chooser.querySelector<HTMLElement>('[role="group"]');
    if (!group) continue;
    const buttons = group.querySelectorAll('button');
    const panels = chooser.querySelectorAll<HTMLElement>('[data-panel]');

    function select(selected: number) {
      buttons.forEach((button, index) => {
        button.setAttribute('aria-pressed', String(index === selected));
        panels[index].hidden = index !== selected;
      });
    }

    buttons.forEach((button, index) => {
      button.addEventListener('click', () => select(index));
    });
    select(0);
    chooser.dataset.enhanced = '';
    group.hidden = false;
  }
}
