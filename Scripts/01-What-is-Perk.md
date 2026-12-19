# What is Perk?

## 01 · The second you land

Imagine you open your account page and it says, “Hello, Alice.”

Here's a slightly odd question. Who said hello?

Did the server know your name, send you an empty box, send you a program to fill the box, and then wait for the program to come back and ask what your name was?

Or did it just say, “Hello, Alice”?

Open the original response from the Perk account demo and you can find the greeting. It's there in the HTML. If the connection drops before the JavaScript arrives, you still know whose account you're looking at.

Now click Edit profile once the page is ready. A text field opens with Alice's name already in it. You can mess around with the spelling, change your mind, hit Cancel. The server doesn't need to hear about any of that.

Then click Show recent activity. Now we do go back to the server. You've asked a new question.

That's Perk in about thirty seconds. It's a web framework where you write a component that looks a lot like Svelte. A compiler turns the template into Rust that can render the page, and generates JavaScript for the work the browser needs to do.

And you can explain why each trip across the network happened in terms of something Alice actually wanted.

## 02 · The two people who read your code

When I write a web page, I've got two audiences in mind.

There's the person who's going to open it on their phone. And there's the poor soul who's going to open it in a text editor in six months' time and try to work out why the Save button is grey.

Quite often that's me.

For the person in the editor, I want the rule for disabling Save right there on the button. I want to see the name you're typing, the name we already have, and the comparison between the two. I want the styles close enough that I can see what a disabled button looks like.

For the person on the phone, the organisation of my source code is of absolutely no interest. They want to know whether their name's been changed.

Perk gives the compiler a job in between those two people. Let me organise my work around the feature. Then work out which bits of that feature the visitor actually needs to download and run.

I like that arrangement. I can have quite a sophisticated set of tools for making a very ordinary page. And the person reading it gets a very ordinary page.

## 03 · Where's the Rust?

If you tell somebody you're using a Rust web framework, then show them a Perk component, a perfectly reasonable question is, “Where's the Rust?”

Because I'm looking at a heading. A bit of CSS. There's a click handler up there, and that's JavaScript. Have you opened the right file?

Yes. The Rust is in two places.

There's the Rust you write. Say you need the current user's account. You write a function that checks who's asking, talks to your service and returns the information you want the page to use.

Then there's the Rust you get. You write a heading with the person's name in braces. Perk generates the Rust that writes the opening tag, puts the name into the document as escaped text and closes the heading.

When you build the application, that code goes through the Rust compiler along with yours.

So if you want to change a heading to a paragraph, you change a heading to a paragraph. You don't have to sit there building strings in Rust.

And when somebody visits the page, you don't have to start up a JavaScript engine on the server to find out what a paragraph looks like.

## 04 · The page that does more with less

Which of these do you think needs JavaScript?

A little counter with a plus button. Or a to-do application where I can add tasks, complete them, filter them, delete individual ones and clear everything I've finished.

In the Perk examples, it's the counter.

The counter has a very particular promise. I press plus, that number changes right here, and we leave the server out of it.

The to-do list makes a different promise. Send the change to Rust and show me the list as it stands after that change. The browser already knows how to submit a form. It already knows how to follow a link to show me the completed items.

There is a cost. I'm making a trip to the server when I tick something off. On a slow connection, I'd feel that. And this particular demo keeps the list in memory, so if you stop the server, there goes your shopping.

But look how much you can do with the things a browser turns up knowing how to do.

Counting features is a terrible way of guessing how much code needs to run on somebody else's machine. Ask where the answer to each click lives.

## 05 · An article with a very expensive button

Here's a design exercise. You've got a beautiful article. Ten thousand people are going to read it. At the bottom there's a little button that says, “Was this useful?”

What would you be willing to make all ten thousand people download for the benefit of the forty people who press it?

Those are made-up numbers. But that's a real decision you make every time you put a little bit of software into a document.

With Perk, I can start with the article. Build it ahead of time. Serve the file. I can make the feedback link take you to a separate page. Or, with a server handling the submission, I can give you a form. Maybe I really want the button to change in place and let you undo your vote. Fine. Now I've got a reason to add some browser behaviour.

Then I run Perk routes and look at the difference.

I think that's a much more interesting design meeting. Somebody can say, “Actually, undo matters, because people hit the wrong one on mobile.” Great. Let's spend some bytes on undo.

I want to be able to point at the thing we bought.

## 06 · The shortest tour

Perk lets you write a web page in one dot perk file. You can put your markup, your script and your styles together.

Rust can turn that page into HTML ahead of time, or when a request comes in. If something needs to change while you're looking at it, the compiler can generate the JavaScript to do that.

You can build a site out of static files. You can run a Rust application with sessions and forms. You can have a public article and a private account page in the same project.

And if you want to understand the whole idea, try this. Write a page with a heading. Look at what it ships. Give it a button that changes the heading. Look again.

That difference is where Perk gets interesting.
