//! Parses the rhythm DSL into length-annotated trees while bounding expansion.

use crate::compiler::{CompileError, CompileErrorKind};

const MAX_DEPTH: usize = 128;

/// An expanded rhythm tree. Explicit groups, including unary groups, are preserved.
#[derive(Debug, PartialEq, Eq)]
pub enum Node {
    Unit,
    Group {
        children: Vec<Node>,
        length_units: usize,
    },
}

impl Node {
    pub fn length_units(&self) -> usize {
        match self {
            Self::Unit => 1,
            Self::Group { length_units, .. } => *length_units,
        }
    }

    /// A rectangle splits into children only when a child is itself a group.
    pub(crate) fn split_children(&self) -> Option<&[Node]> {
        match self {
            Self::Group { children, .. }
                if children
                    .iter()
                    .any(|node| matches!(node, Self::Group { .. })) =>
            {
                Some(children)
            }
            _ => None,
        }
    }
}

pub(crate) fn parse_rhythms(
    input: &str,
    remaining_nodes: &mut usize,
) -> Result<Vec<Node>, CompileError> {
    let mut parser = Parser {
        rest: input,
        offset: 0,
        rhythm: 0,
        remaining_nodes,
    };
    let mut trees = Vec::new();

    loop {
        trees.push(parser.parse_node(1)?);
        parser.skip_space();
        match parser.peek() {
            None => return Ok(trees),
            Some(';') => {
                parser.advance(1);
                parser.rhythm += 1;
            }
            _ => return Err(parser.syntax("expected a top-level ';' or end of input")),
        }
    }
}

struct Parser<'a, 'budget> {
    rest: &'a str,
    offset: usize,
    rhythm: usize,
    remaining_nodes: &'budget mut usize,
}

impl Parser<'_, '_> {
    fn parse_node(&mut self, depth: usize) -> Result<Node, CompileError> {
        self.skip_space();
        self.check_depth(depth)?;
        match self.peek() {
            Some('(') => self.parse_group(depth),
            Some('0'..='9') => self.parse_integer(depth),
            _ => Err(self.syntax("expected a positive integer or '('")),
        }
    }

    fn parse_group(&mut self, depth: usize) -> Result<Node, CompileError> {
        self.reserve_nodes(1)?;
        self.advance(1);
        self.skip_space();
        if self.peek() == Some(')') {
            return Err(self.syntax("empty group"));
        }

        let mut children = Vec::new();
        let mut length_units = 0usize;
        loop {
            let child = self.parse_node(depth + 1)?;
            length_units = length_units
                .checked_add(child.length_units())
                .ok_or_else(|| self.limit("rhythm length overflow"))?;
            children.push(child);
            self.skip_space();
            match self.peek() {
                Some(')') => {
                    self.advance(1);
                    return Ok(Node::Group {
                        children,
                        length_units,
                    });
                }
                None => return Err(self.syntax("expected ')' to close the group")),
                _ => {}
            }
        }
    }

    fn parse_integer(&mut self, depth: usize) -> Result<Node, CompileError> {
        let width = self.rest.bytes().take_while(u8::is_ascii_digit).count();
        let length = self.rest[..width]
            .parse::<usize>()
            .map_err(|_| self.limit("integer length overflow"))?;
        let node = match length {
            0 => return Err(self.syntax("length must be positive")),
            1 => {
                self.reserve_nodes(1)?;
                Node::Unit
            }
            _ => {
                self.check_depth(depth + 1)?;
                let nodes = length
                    .checked_add(1)
                    .ok_or_else(|| self.limit("integer length overflow"))?;
                self.reserve_nodes(nodes)?;
                Node::Group {
                    children: (0..length).map(|_| Node::Unit).collect(),
                    length_units: length,
                }
            }
        };
        self.advance(width);
        Ok(node)
    }

    fn check_depth(&self, depth: usize) -> Result<(), CompileError> {
        if depth > MAX_DEPTH {
            return Err(self.limit("rhythm depth exceeds 128 nodes"));
        }
        Ok(())
    }

    fn reserve_nodes(&mut self, count: usize) -> Result<(), CompileError> {
        *self.remaining_nodes = self
            .remaining_nodes
            .checked_sub(count)
            .ok_or_else(|| self.limit("score exceeds 1,000,000 expanded rhythm nodes"))?;
        Ok(())
    }

    fn advance(&mut self, bytes: usize) {
        self.rest = &self.rest[bytes..];
        self.offset += bytes;
    }

    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn skip_space(&mut self) {
        let trimmed = self.rest.trim_start();
        self.advance(self.rest.len() - trimmed.len());
    }

    fn syntax(&self, message: &'static str) -> CompileError {
        self.error(CompileErrorKind::RhythmSyntax(message))
    }

    fn limit(&self, message: &'static str) -> CompileError {
        self.error(CompileErrorKind::Limit(message))
    }

    fn error(&self, kind: CompileErrorKind) -> CompileError {
        CompileError {
            scene_index: None,
            rhythm_index: Some(self.rhythm),
            byte_offset: Some(self.offset),
            kind,
        }
    }
}
