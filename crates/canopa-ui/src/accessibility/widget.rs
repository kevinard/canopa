//! A transparent wrapper reporting a [`Node`] to the collecting operation, or
//! translating the nodes of a view embedded with another message type.
//!
//! It shares the wrapped widget's tree state, so adding or removing semantics
//! never resets focus, scrolling or typed drafts.
use super::Node;
use iced::advanced::widget::{Id, operation};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector};
use std::{any::Any, sync::Arc};

/// Describe `content` with `node`.
///
/// For a node with nothing to draw (a live region announcing a count), wrap a
/// plain `space()`: `Row`/`Column::push` drops a child with a fixed zero width
/// or height, and the node with it.
pub fn semantic<'a, M, Theme, Renderer>(
    node: Node<M>,
    content: impl Into<Element<'a, M, Theme, Renderer>>,
) -> Element<'a, M, Theme, Renderer>
where
    M: Clone + Send + 'static,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    Element::new(Semantic {
        hook: Hook::Report(Box::new(Report(node))),
        content: content.into(),
    })
}

/// [`Element::map`] that keeps the semantics of `content`: a plain `map` hides
/// them, because their messages have the type of the embedded view.
pub fn map<'a, A, B, Theme, Renderer>(
    content: Element<'a, A, Theme, Renderer>,
    convert: impl Fn(A) -> B + Send + Sync + 'static,
) -> Element<'a, B, Theme, Renderer>
where
    A: Clone + Send + 'static,
    B: Clone + Send + 'static,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    let convert: Arc<dyn Fn(A) -> B + Send + Sync> = Arc::new(convert);
    let nodes = convert.clone();
    Element::new(Semantic {
        hook: Hook::Translate(Box::new(move |state, forward| {
            match state.downcast_ref::<Report<A>>() {
                Some(Report(node)) => forward(&mut Report(node.clone().map(nodes.clone()))),
                None => forward(state),
            }
        })),
        content: content.map(move |message| convert(message)),
    })
}

/// What the wrapper hands to [`Operation::custom`].
pub(crate) struct Report<M>(pub(crate) Node<M>);

/// Passes a custom state on, translated if it is a node of the embedded view.
type Translate = dyn Fn(&mut dyn Any, &mut dyn FnMut(&mut dyn Any)) + Send + Sync;

enum Hook<M> {
    Report(Box<Report<M>>),
    Translate(Box<Translate>),
}

/// Forwards everything to `inner` except the nodes it translates.
struct Translating<'a> {
    inner: &'a mut dyn Operation,
    translate: &'a Translate,
}

impl Operation for Translating<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let translate = self.translate;
        self.inner
            .traverse(&mut |inner| operate(&mut Translating { inner, translate }));
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        self.inner.container(id, bounds);
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        self.inner
            .scrollable(id, bounds, content_bounds, translation, state);
    }
    fn focusable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        self.inner.focusable(id, bounds, state);
    }
    fn text_input(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        state: &mut dyn operation::TextInput,
    ) {
        self.inner.text_input(id, bounds, state);
    }
    fn text(&mut self, id: Option<&Id>, bounds: Rectangle, text: &str) {
        self.inner.text(id, bounds, text);
    }
    fn custom(&mut self, id: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        let inner = &mut *self.inner;
        (self.translate)(state, &mut |state| inner.custom(id, bounds, state));
    }
}

struct Semantic<'a, M, Theme, Renderer> {
    hook: Hook<M>,
    content: Element<'a, M, Theme, Renderer>,
}

impl<M, Theme, Renderer> Widget<M, Theme, Renderer> for Semantic<'_, M, Theme, Renderer>
where
    M: Clone + Send + 'static,
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }
    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }
    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }
    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = &mut self.content;
        match &mut self.hook {
            Hook::Report(node) => {
                operation.custom(None, layout.bounds(), node.as_mut());
                operation.traverse(&mut |operation| {
                    content
                        .as_widget_mut()
                        .operate(tree, layout, renderer, operation);
                });
            }
            Hook::Translate(translate) => content.as_widget_mut().operate(
                tree,
                layout,
                renderer,
                &mut Translating {
                    inner: operation,
                    translate: &**translate,
                },
            ),
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}
