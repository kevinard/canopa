#!/usr/bin/env python3
"""Independent libatspi client, only used against fixture-owned accessibility buses."""
import argparse
import json
import time
import gi
gi.require_version('Atspi', '2.0')
from gi.repository import Atspi, GLib

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--window',required=True)
parser.add_argument('--name')
parser.add_argument('--role',help='Only match this role name')
parser.add_argument('--gone',action='store_true',help='Wait until no such node remains')
parser.add_argument('--dump',action='store_true',help='Print every named node of the window as [role, name, states]')
parser.add_argument('--value')
parser.add_argument('--select',nargs=2,type=int)
parser.add_argument('--click',action='store_true')
args=parser.parse_args()

if not args.dump and args.name is None:parser.error('--name is required without --dump')

def find(node,name,role=None,depth=0):
    if node is None or depth>15:return None
    try:
        if node.get_name()==name and role in (None,node.get_role_name()):return node
        for i in range(min(node.get_child_count(),256)):
            result=find(node.get_child_at_index(i),name,role,depth+1)
            if result:return result
    except GLib.Error:pass
    return None

def dump(node,depth=0):
    if node is None or depth>15:return
    try:
        if node.get_name():
            states=node.get_state_set()
            yield [node.get_role_name(),node.get_name(),
                   [name for name in ('SELECTED','FOCUSED','CHECKED','SENSITIVE')
                    if states.contains(getattr(Atspi.StateType,name))]]
        for i in range(min(node.get_child_count(),256)):
            yield from dump(node.get_child_at_index(i),depth+1)
    except GLib.Error:pass

def pump():
    while GLib.MainContext.default().iteration(False):pass
    time.sleep(.05)

if args.dump:
    window=find(Atspi.get_desktop(0),args.window)
    print(json.dumps(list(dump(window)) if window else None))
    raise SystemExit

end=time.monotonic()+6
node=None
while time.monotonic()<end:
    window=find(Atspi.get_desktop(0),args.window)
    node=find(window,args.name,args.role) if window else None
    if bool(node)!=args.gone:break
    pump()
if args.gone:
    if node:raise RuntimeError('fixture accessibility node remains')
    raise SystemExit
if not node:raise RuntimeError('requested fixture accessibility node missing')
if args.value is not None:
    assert Atspi.EditableText.set_text_contents(node, args.value)
elif args.select:
    assert Atspi.Text.set_selection(node, 0, *args.select)
elif args.click:
    assert Atspi.Action.do_action(node, 0)
else:
    text=node.get_text_iface()
    value=Atspi.Text.get_text(node,0,-1) if text else ''
    print(json.dumps({'name':node.get_name(),'role':node.get_role_name(),'text':value}))
