# Perk and coding agents

## 25 · What I'd actually say to an agent

Here's a job I'd give a coding agent in Perk. I'll give you the actual wording.

“Open the account demo. Add a character count beside the display name while I'm editing it. Use the draft that's already there. Keep the saved greeting as it is until I save. If I cancel and reopen the editor, the count should match the original name. Show me a browser test that types a longer name and proves there were no requests while I was typing.”

That's the whole brief.

Notice how much of the architecture I've just specified without giving it a single line of code.

There are two versions of the name. They have different lifetimes. There's a particular moment when one is allowed to replace the other. And the network has absolutely no business being involved in counting the letters as I type.

An agent with access to the project can open the template, find the existing binding, make the change, run the checks and drive a browser.

Where's the AI in the finished page?

In this example, nowhere. There's a number next to an input. You could turn the agent off, take the machine it ran on and drop it in the sea, and that number would carry on working.

Please don't do that to your laptop.

## 26 · Give it a neighbour

If a coding agent keeps writing almost-correct code for a framework, try giving it a neighbour.

By which I mean, show it the nearest working example of the thing you want.

Perk has a very particular trap here. The syntax looks familiar. If you've seen Svelte, your eye can get a long way through a Perk file without stopping. A model can get a long way through writing one for exactly the same reason.

And then it reaches for a facility that exists in the other framework.

So if I'm asking for a little quantity calculator, I'll point it at the quantity editor in the test pages. If I want it to keep track of an input while I reorder a list, I'll give it the editable records example. If I want a form that works with scripts switched off, I'll give it the to-do list.

Then I'll ask it to tell me which part of the example it's going to reuse and which part is different.

Listen to the answer. If it says it's going to copy the way the quantity editor saves orders, we've caught something. That Save button puts a value into local state. Refresh the page and you're going to have a fairly unhappy customer.

A working example tells the agent how to do something. You still need to tell it how long an order ought to exist.

## 27 · A compiler that can answer back

There's a funny exchange you can have with an AI coding assistant. You ask, “Are you sure that's valid?” And you get a longer, more beautifully written version of the same mistake.

With Perk, there are several much more interesting places to send that question.

Perk check can read the templates and tell you where something went wrong. Ask for JSON and the agent gets a file, a location, a severity, a message and sometimes a suggestion. It can go straight back to the expression it just wrote.

Perk types can print TypeScript declarations for the routes, the data exposed to those pages and the replies from actions. Now there's something concrete to consult when the agent thinks a field exists.

Perk routes can tell you whether that page is still static and what it's going to ship to a browser.

And then there's Cargo. The template checker can be happy while you've still got a Rust function that won't compile. So build the app and run the Rust tests too.

What I want in the agent's final answer is wonderfully boring. Which checks did you run? What failed the first time? What changed? Which part haven't you been able to verify?

That last answer is particularly valuable. It tells me where to spend my next five minutes.

## 28 · Let the agent use the thing

Imagine asking an agent to fix a button, and then giving it a way to actually press the button.

Perk Test has an MCP server. MCP stands for Model Context Protocol. All you need to know for this example is that a compatible coding assistant can use a set of tools supplied by the project.

You configure the client to start Perk test M C P in the app directory. The client and the tool talk through standard input and output.

Let's use the Hello example. Have the agent open the home page and take a snapshot. Find the button whose accessible name is Increase. Start recording. Click it. Check that the count says one.

Now save that interaction as a YAML test called increase.

There's a small but important change of ownership there. A minute ago the knowledge of how to check that button was sitting in a conversation. Now it's a file in the project. The next person can read it, run it, disagree with it, improve it.

A practical detail. The recorder saves the values you type. Use a test account and fake information.

And read the test before you keep it. If it presses Increase and then checks that the Increase button is still there, technically we've learnt something. We haven't learnt a great deal about arithmetic.

## 29 · The screenshot would pass

Here's a test I'd love to see more agents write.

Open the Hello example in Perk. There's a heading that says “Hello, world.” Type Nick into the box. The heading should now say “Hello, Nick.”

So far, very easy to demonstrate. Here's the screenshot. Looks great.

Now look at what the test in the project actually checks.

Was “Hello, world” in the HTML that came from the server? Did the browser agree with that first render? Once we started tracking, did typing Nick make any requests? Did the page reload? Were there any errors?

You could build a version of this feature that sends a request for N, another one for I, another one for C and another one for K. On a fast local machine the final screenshot might be identical.

And now we've invented a system for transmitting people's half-typed names to a server.

This is why I like asking agents for tests of things that shouldn't happen. A surprising amount of good engineering is an absence. No extra request. No lost draft. No second read. No private field in the response.

You need a way to see an absence.

## 30 · Teach it to disappoint you

If an agent's written a test for a new feature, one of my favourite follow-ups is, “Show me that test failing for the reason we care about.”

Say we're working on Cancel in the Perk account editor.

The agent writes a test. Opens the editor. Types a different name. Presses Cancel. Checks that the form disappears.

Lovely. Let's imagine I take out the line that puts the old name back. Does the test go red?

No. The form still disappears.

We've just found a gap between two meanings of Cancel. The agent tested whether I could get out of the editor. I was asking whether I could abandon a change.

Add one more click. Open the editor again. Read the value in the field.

Now we have a test that can tell those two implementations apart. In an isolated working copy, you can try it against the broken behaviour, put the fix in and run it again.

Perk's coverage report can help you find branches nobody ever exercised. But both versions of that first test could hit the Cancel handler.

A coverage report can tell you the door opened. You still have to check what was in the room.

## 31 · What stays with the human?

Suppose tomorrow morning a coding agent could implement any Perk page you asked for, perfectly, in ten seconds.

You're still going to have a long meeting about the word Refresh.

I'm editing a record. I've got half a paragraph of unsaved changes. Somebody else has updated the record. I press Refresh. What happens?

Do I lose my work? Do I keep my version and get a warning? Do we try to merge the two? Do we let me see what's changed before I decide?

Perk has an editor example with two separate buttons. One refreshes the source while preserving edits. The other explicitly discards edits and resets from the source.

An agent can find those two mechanisms. It can wire them up. It can write a beautiful test demonstrating either outcome.

Which button should be big and blue?

That's a question about how people use your product, how expensive mistakes are and whose time you value. There's no compiler diagnostic for getting that wrong.

The better the agent gets at implementation, the more clearly you hear the questions you used to be able to put off until after lunch.
